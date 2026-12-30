// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The recovery words a person types**: twenty-four fields that are filled as one.
//!
//! A space or Enter goes on to the next word and a paste fills as many as it holds. The words are
//! kept in lowercase, as the daemon is sent them.
//!
//! Zeroed when dropped: each tile's text, what is pasted, the lowercase copies, and the words joined
//! for the answer. Only freed: the markup of the words ([`Field::html`], [`Form::html`] and the
//! parts the page is made from), the document the page is parsed into, and the pixels and glyphs
//! drawn from it, as for the card that shows a person their words (`door.rs`).

use kotton_wire::ipc::SecretText;
use kotton_wire::WordsRefusal;
use zeroize::Zeroizing;

use super::{Field, Focus, Form, PromptKey};

/// How many words there are.
pub(crate) const WORDS: usize = 24;
/// The most characters of one word that are taken. The longest recovery word has eight.
const WORD_MAX: usize = 32;

#[cfg(test)]
thread_local! {
    /// How many times this thread joined the words.
    pub(crate) static JOINED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What is wrong with the words, which the card says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wrong {
    /// The daemon did not take them, and what it named has not changed since.
    Refused(WordsRefusal),
    /// More were pasted than there is room for from the word the caret is in.
    TooMany { pasted: usize, room: usize },
    /// What was pasted has something in it that is too long for a word.
    NotWords,
}

/// What the form knows of the words besides what is typed.
#[derive(Default)]
pub(super) struct Words {
    refused: Option<WordsRefusal>,
    /// Why the last paste was not taken, until the next key.
    pasted: Option<Wrong>,
}

impl Words {
    /// The number of the field whose word is no recovery word.
    pub(super) fn bad(&self) -> Option<usize> {
        match self.refused {
            Some(WordsRefusal::NotAWord { number }) => {
                (number as usize).checked_sub(1).filter(|n| *n < WORDS)
            }
            _ => None,
        }
    }
}

impl Field {
    /// Put `text` in the place of all there was, with the caret at its end.
    fn hold_word(&mut self, text: &str) {
        self.remove(0..self.value.as_str().len());
        self.insert(Zeroizing::new(text.to_ascii_lowercase()).as_str());
    }
}

impl Form {
    /// The twenty-four words, with those typed before and what the daemon said of them. The caret
    /// is in the one it named, or else in the first that is empty.
    pub(crate) fn words(before: &SecretText, refused: Option<WordsRefusal>) -> Self {
        let empty = || Field {
            word: true,
            ..Field::plain("", "", WORD_MAX)
        };
        let mut form = Self::new((0..WORDS).map(|_| empty()).collect());
        for (field, word) in form
            .fields
            .iter_mut()
            .zip(before.expose().split_whitespace())
        {
            field.hold_word(word);
        }
        let words = Words {
            // A question that comes back with no words in it says nothing of them.
            refused: refused.filter(|_| form.first_empty().is_none()),
            pasted: None,
        };
        form.focus = match words.bad().or(form.first_empty()) {
            Some(n) => Focus::Field(n),
            None => Focus::Nowhere,
        };
        form.words = Some(words);
        form
    }

    fn first_empty(&self) -> Option<usize> {
        let empty = |field: &Field| field.value.as_str().is_empty();
        self.fields.iter().position(empty)
    }

    /// How many words are in. The one being typed is not, until it is the last to be.
    pub(crate) fn words_in(&self) -> usize {
        let being_typed = |n| self.first_empty().is_some() && self.focus == Focus::Field(n);
        let fields = self.fields.iter().enumerate();
        fields
            .filter(|(n, field)| !field.value.as_str().is_empty() && !being_typed(*n))
            .count()
    }

    /// What is wrong with the words as they stand.
    pub(crate) fn words_wrong(&self) -> Option<Wrong> {
        let words = self.words.as_ref()?;
        words.pasted.or(words.refused.map(Wrong::Refused))
    }

    /// Whether every word is in and they are not the ones the daemon refused. It joins none of
    /// them, so it can be asked at every key and every drawing.
    pub(crate) fn words_ready(&self) -> bool {
        let refused = |words: &Words| words.refused.is_some();
        self.first_empty().is_none() && !self.words.as_ref().is_none_or(refused)
    }

    /// All of the words, a space between each two, for the answer. `None` until they are ready.
    pub(crate) fn whole_words(&self) -> Option<SecretText> {
        if !self.words_ready() {
            return None;
        }
        #[cfg(test)]
        JOINED.with(|joined| joined.set(joined.get() + 1));
        let long = |field: &Field| field.value.as_str().len() + 1;
        let mut all = Zeroizing::new(String::with_capacity(self.fields.iter().map(long).sum()));
        for field in &self.fields {
            if !all.is_empty() {
                all.push(' ');
            }
            all.push_str(field.value.as_str());
        }
        Some(SecretText::new(all.as_str()))
    }

    /// Word `n` is not what it was: what the daemon said of it, or of all of them, is over.
    fn word_changed(&mut self, n: usize) {
        if let Some(words) = &mut self.words {
            if words.bad().is_none_or(|bad| bad == n) {
                words.refused = None;
            }
        }
    }

    /// From a word that is in to the next, and from the last to the first that is empty. From an
    /// empty one nowhere: a space pressed twice passes over no word.
    fn next_word(&mut self, n: usize) {
        if self.fields[n].value.as_str().is_empty() {
            return;
        }
        let next = Some(n + 1).filter(|n| *n < WORDS).or(self.first_empty());
        if let Some(next) = next {
            self.set_focus(Focus::Field(next));
        }
    }

    /// A key in word `n`. Whether it was one of the words' own, and not the field's.
    pub(super) fn word_key(&mut self, n: usize, key: &PromptKey) -> bool {
        match key {
            PromptKey::Composing(..) => {}
            PromptKey::Text(text) if text.as_str().trim().is_empty() => self.next_word(n),
            PromptKey::Text(text) if text.as_str().trim().contains(char::is_whitespace) => {
                self.paste_words(text.as_str());
            }
            PromptKey::Text(text) => {
                let text = Zeroizing::new(text.as_str().trim().to_ascii_lowercase());
                if self.fields[n].insert(&text) {
                    self.word_changed(n);
                }
            }
            // In the last word, once all are in, Enter is the button's.
            PromptKey::Enter if n + 1 < WORDS || self.first_empty().is_some() => self.next_word(n),
            PromptKey::Backspace | PromptKey::Delete => {
                let field = &mut self.fields[n];
                let before = field.value.as_str().len();
                let at_start = field.caret == 0 && field.selected().is_empty();
                if *key == PromptKey::Backspace && at_start {
                    if let Some(n) = n.checked_sub(1) {
                        self.set_focus(Focus::Field(n));
                        let field = &mut self.fields[n];
                        field.put_caret(field.value.as_str().len());
                    }
                } else {
                    field.key(key);
                    if field.value.as_str().len() != before {
                        self.word_changed(n);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// The next key is here, so why a paste was not taken has been read.
    pub(super) fn paste_was_read(&mut self) {
        if let Some(words) = &mut self.words {
            words.pasted = None;
        }
    }

    /// Put the clipboard's words in: all twenty-four over whatever was there, one at the caret, and
    /// any other number from the word the caret is in. All of them go in or none does.
    pub(super) fn paste_words(&mut self, text: &str) {
        self.paste_was_read();
        let pasted = text.split_whitespace().count();
        let at = match self.focus {
            _ if pasted >= WORDS => 0,
            Focus::Field(n) => n,
            _ => return,
        };
        let too_long = |word: &str| word.chars().count() > WORD_MAX;
        let wrong = if pasted > WORDS - at {
            Some(Wrong::TooMany {
                pasted,
                room: WORDS - at,
            })
        } else if text.split_whitespace().any(too_long) {
            Some(Wrong::NotWords)
        } else {
            None
        };
        if let (Some(_), Some(words)) = (wrong, &mut self.words) {
            words.pasted = wrong;
            return;
        }
        if pasted == 1 {
            self.word_key(at, &PromptKey::Text(super::printable(text)));
            return;
        }
        for (n, word) in (at..).zip(text.split_whitespace()) {
            self.fields[n].hold_word(word);
            self.word_changed(n);
        }
        if pasted > 0 {
            self.set_focus(self.first_empty().map_or(Focus::Act, Focus::Field));
        }
    }
}
