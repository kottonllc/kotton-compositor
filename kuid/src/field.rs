// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a person types into the compositor's own questions: one field, and the form that holds
//! a prompt's fields and its buttons.
//!
//! Nothing here knows a window. A key, a press and composed text arrive as values, and what is
//! drawn leaves as markup, so every rule is tested without one.
//!
//! A *character* is what a person sees as one: an extended grapheme cluster.

use std::ops::Range;

use blitz_dom::{BaseDocument, Node};
use kotton_wire::ipc::SecretText;
use parley::Cluster;
use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroizing;

use crate::host_file_save::NotSaved;
use crate::host_line::{self, Refused, LINE_MAX};
use kotton_wire::LineRefusal;

pub(crate) mod words;
pub(crate) use words::{Wrong, WORDS};

/// How many characters a field takes when its prompt does not say.
pub(crate) const FIELD_MAX: usize = 256;

/// The room a field keeps for each character, in bytes. It is what bounds a character made of
/// many code points, and it lets a field's buffer be allocated once: a buffer that grew would
/// leave a copy of what was typed in the memory it moved out of.
const BYTES_PER_CHAR: usize = 32;

/// What draws the inside of a field, in the terms of `ui/tokens.css`. The well round it is the
/// card's own.
pub(crate) const FIELD_STYLE: &str = "
.line { flex: 1; min-width: 0; white-space: pre-wrap; word-break: break-all; }
.composing { text-decoration: underline; }
.selected { background: var(--door-quiet); }
.show { flex: none; margin-left: auto; padding-left: var(--space-3); font-family: var(--font-ui);
  font-size: var(--text-footnote); color: var(--color-text-secondary); }
.hint { color: var(--color-text-tertiary); }
.caret { display: inline-block; width: var(--border-hairline); height: 1.15em;
  margin-right: calc(-1 * var(--border-hairline)); vertical-align: text-bottom;
  background: var(--color-text); }
.hidden { background: transparent; }
";

/// What a masked field draws for one character.
const DOT: &str = "\u{2022}";

/// The id of the button that declines.
pub(crate) const PROMPT_DECLINE_ID: &str = "prompt-decline";
/// The id of the button that acts.
pub(crate) const PROMPT_ACT_ID: &str = "prompt-act";
/// The id of the text button under them.
pub(crate) const PROMPT_WAY_ID: &str = "prompt-way";
/// The id of the caret, which is in the document only while a field has the focus.
const CARET_ID: &str = "prompt-caret";
/// A field's well is this and its number.
const FIELD_ID: &str = "prompt-field-";
/// The line of text in a field's well is this and its number.
const LINE_ID: &str = "prompt-line-";
/// A masked field's control to show what was typed is this and its number.
const SHOW_ID: &str = "prompt-show-";
/// One of the choices a card of the front door lists is this and its number.
pub(crate) const PROMPT_CHOICE_ID: &str = "prompt-choice-";
/// The control beside a host's line, by the field's number.
const ASIDE_ID: &str = "prompt-aside-";

/// The most characters of a host's line that are drawn while it is typed, which one row holds.
const LINE_DRAWN: usize = 22;
/// The length of the longest recovery word, which its tile holds. Of a longer one this many are
/// drawn, so that there is room to say that there is more.
const WORD_LONGEST: usize = 8;
const WORD_DRAWN: usize = 6;
/// The most characters of what a host gave. A host file is no longer.
const GIVEN_MAX: usize = kotton_wire::host_file::MAX_BYTES;
/// Drawn where there is more of it.
const MORE: &str = "\u{2026}";

/// **Text a person typed.** Its `Debug` is one fixed word, and its memory is zeroed when it is
/// dropped.
///
/// It covers what a field holds, the text being composed in it, text pasted into it, and the
/// answer until it becomes the wire's own [`SecretText`] ([`Self::secret`]), which is zeroed
/// when it is dropped too, as the frame it is written in is.
///
/// It does not cover:
/// - what the window system and winit hold while they deliver a key or composed text;
/// - the escaped text, the HTML and the document that draw a plain field, or a masked one
///   while a person holds its control to see it.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Held(Zeroizing<String>);

impl Held {
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }

    /// The text as the wire's own type, for the answer.
    pub(crate) fn secret(&self) -> SecretText {
        SecretText::new(self.as_str())
    }
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Held")
    }
}

impl From<String> for Held {
    fn from(text: String) -> Self {
        Self(Zeroizing::new(text))
    }
}

impl From<&str> for Held {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

/// `text` without its line breaks and control characters.
pub(crate) fn printable(text: &str) -> Held {
    let mut kept = Zeroizing::new(String::with_capacity(text.len()));
    kept.extend(
        text.chars()
            .filter(|c| !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}')),
    );
    Held(kept)
}

/// **A key as a prompt reads it.** Text is what a key or an input method types; the rest are
/// the keys a prompt answers to, or something it ignores.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PromptKey {
    Text(Held),
    /// The text an input method is composing and where its caret is in it, in bytes. Empty
    /// when it is composing nothing.
    Composing(Held, Option<usize>),
    /// The paste chord. Whoever holds the clipboard reads it and calls [`Form::paste`].
    Paste,
    /// The chord that selects all of a field.
    SelectAll,
    /// Shift with a key that moves the caret: what it moves over is selected.
    Select(Step),
    Enter,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Tab {
        back: bool,
    },
    Other,
}

/// Where a key takes the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Left,
    Right,
    Home,
    End,
}

/// How long after a press a second one in its place makes a double click, in seconds, and how far
/// from it that may be, each way. They are Blitz's own.
const DOUBLE_CLICK: (f64, f32) = (0.5, 2.0);

/// Text being composed at a field's caret. It is drawn and is not part of the value.
struct Composing {
    text: Held,
    /// Where the input method shows its caret; `None` hides it.
    caret: Option<usize>,
}

/// What a field that takes a host's line knows of it ([`host_line`]).
#[derive(Default)]
struct Line {
    /// The line is whole, and this is drawn in its place.
    shown: Option<String>,
    refused: Option<Refused>,
    /// The line's opening part went before the `:` that ends it was typed.
    colon_owed: bool,
}

/// What a field that takes what a host gave knows of it: why what was given before was not taken.
struct Given {
    refused: Option<Refused>,
}

/// **One line of text a person types.** The caret moves by whole characters; what is
/// between it and the anchor is selected, and nothing is copied out.
pub(crate) struct Field {
    label: String,
    hint: String,
    masked: bool,
    max: usize,
    value: Held,
    /// A byte offset into the value, always between two characters.
    caret: usize,
    /// The other end of what is selected, as the caret is one; the caret's own place while nothing
    /// is. What is typed next goes in the place of what is selected, and the caret is not drawn while
    /// anything is. Text being composed is drawn there, and what is selected is in the value until it
    /// is committed.
    anchor: usize,
    composing: Option<Composing>,
    line: Option<Line>,
    /// It takes what a host gave ([`Self::given`]).
    given: Option<Given>,
    /// It is one of the recovery words ([`Form::words`]).
    word: bool,
}

impl Field {
    /// A field that draws what is typed. `hint` is drawn while it is empty.
    pub(crate) fn plain(label: impl Into<String>, hint: impl Into<String>, max: usize) -> Self {
        Self {
            label: label.into(),
            hint: hint.into(),
            masked: false,
            max,
            value: Held(Zeroizing::new(String::with_capacity(max * BYTES_PER_CHAR))),
            caret: 0,
            anchor: 0,
            composing: None,
            line: None,
            given: None,
            word: false,
        }
    }

    /// A field that takes what a host gave its person, with why what was given before was not taken.
    /// It may be an invite, which lets its holder in: a dot is drawn for each character of it, as for
    /// a passphrase, with no control that shows it. `hint` is drawn while it is empty.
    pub(crate) fn given(hint: impl Into<String>, refused: Option<Refused>) -> Self {
        Self {
            masked: true,
            given: Some(Given { refused }),
            ..Self::plain("", hint, GIVEN_MAX)
        }
    }

    /// A field that takes a host's line, with why the one before it was not taken.
    pub(crate) fn host_line(label: impl Into<String>, refused: Option<Refused>) -> Self {
        Self {
            line: Some(Line {
                refused,
                ..Line::default()
            }),
            ..Self::plain(label, "", LINE_MAX)
        }
    }

    /// The same with `text` in it, all of it selected.
    pub(crate) fn holding(mut self, text: &str) -> Self {
        self.insert(text);
        self.select_all();
        self
    }

    /// A field that draws a dot for each character.
    pub(crate) fn masked(label: impl Into<String>, max: usize) -> Self {
        Self {
            masked: true,
            ..Self::plain(label, "", max)
        }
    }

    pub(crate) fn value(&self) -> &Held {
        &self.value
    }

    /// Every place the caret can stand, in order.
    fn stops(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        let text = self.value.as_str();
        text.grapheme_indices(true)
            .map(|(at, _)| at)
            .chain(std::iter::once(text.len()))
    }

    fn before(&self, at: usize) -> usize {
        self.stops().rev().find(|s| *s < at).unwrap_or(0)
    }

    fn after(&self, at: usize) -> usize {
        self.stops()
            .find(|s| *s > at)
            .unwrap_or(self.value.as_str().len())
    }

    /// The first stop at or past `at`: an edit can join what stood on either side of it into
    /// one character.
    fn stop_from(&self, at: usize) -> usize {
        self.stops()
            .find(|s| *s >= at)
            .unwrap_or(self.value.as_str().len())
    }

    /// Where the caret goes from where it is.
    fn step(&self, to: Step) -> usize {
        match to {
            Step::Left => self.before(self.caret),
            Step::Right => self.after(self.caret),
            Step::Home => 0,
            Step::End => self.value.as_str().len(),
        }
    }

    /// Put the caret at `at`, with nothing selected.
    fn put_caret(&mut self, at: usize) {
        (self.anchor, self.caret) = (at, at);
    }

    /// What is selected, in bytes of the value: empty where nothing is.
    fn selected(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn remove(&mut self, out: Range<usize>) {
        let at = out.start;
        self.value.0.replace_range(out, "");
        self.put_caret(self.stop_from(at));
    }

    fn select_all(&mut self) {
        (self.anchor, self.caret) = (0, self.value.as_str().len());
    }

    /// Put `text` at the caret, or in place of what is selected, without its line breaks and
    /// control characters. Nothing at all goes in, and what is selected stays, when the whole of
    /// it does not fit: half a pasted passphrase would look like one. Whether it went in.
    fn insert(&mut self, text: &str) -> bool {
        self.composing = None;
        let text = printable(text);
        let (value, out) = (self.value.as_str(), self.selected());
        let room = self.max * BYTES_PER_CHAR;
        if text.as_str().is_empty() || value.len() - out.len() + text.as_str().len() > room {
            return false;
        }
        let mut whole = Zeroizing::new(String::with_capacity(room));
        for part in [&value[..out.start], text.as_str(), &value[out.end..]] {
            whole.push_str(part);
        }
        if whole.graphemes(true).count() > self.max {
            return false;
        }
        self.value = Held(whole);
        self.put_caret(self.stop_from(out.start + text.as_str().len()));
        true
    }

    /// Put the clipboard's text in. What begins as a line is all of one, so it goes in the place of
    /// all that was there, and so does any text over a line that is whole. Why it is no host's line
    /// is said at once.
    fn paste(&mut self, text: &str) {
        if self.given.is_some() {
            return self.paste_given(text);
        }
        let Some(line) = &mut self.line else {
            self.insert(text);
            return;
        };
        if printable(text).as_str().is_empty() {
            return;
        }
        // The `:` may be typed next, and what follows it pasted without it.
        line.colon_owed &= text.starts_with(':');
        if line.shown.is_some() || host_line::begins(text) {
            self.select_all();
        }
        if self.insert(text) {
            self.read_line();
            self.say_what_is_wrong();
        } else if let Some(line) = &mut self.line {
            line.refused = Some(Refused::TooLong);
        }
    }

    /// Put the clipboard's text in a field that takes what a host gave, in the place of all that was
    /// there: it is all of one thing.
    fn paste_given(&mut self, text: &str) {
        if printable(text).as_str().is_empty() {
            return;
        }
        self.select_all();
        let fits = self.insert(text);
        if let Some(given) = &mut self.given {
            given.refused = (!fits).then_some(Refused::TooLong);
        }
    }

    /// Read what is typed as a host's line, and let go of its opening part. Of a line of another
    /// kind nothing is kept.
    fn read_line(&mut self) {
        let Some(line) = &mut self.line else {
            return;
        };
        let value = self.value.as_str();
        let owed = std::mem::take(line).colon_owed && !host_line::begins(value);
        let text = value.strip_prefix(':').filter(|_| owed).unwrap_or(value);
        let read = host_line::read(text);
        let kept = match (read, host_line::rest(text)) {
            _ if owed && value.is_empty() => {
                line.colon_owed = true;
                ""
            }
            _ if owed && !value.starts_with(':') => {
                line.refused = Some(Refused::Line(LineRefusal::NotWhole));
                ""
            }
            (Ok(shown), Some(rest)) => {
                line.shown = Some(shown);
                rest.trim_end()
            }
            (Err(LineRefusal::AnotherKind), _) => {
                line.refused = Some(Refused::Line(LineRefusal::AnotherKind));
                ""
            }
            (_, None) => {
                line.refused = Some(Refused::Line(LineRefusal::NotWhole));
                ""
            }
            (_, Some(rest)) => {
                line.colon_owed =
                    rest.is_empty() && !text.ends_with([':', ' ']) && !text.is_empty();
                rest
            }
        };
        let gone = value.len() - kept.len();
        let caret = self.caret.saturating_sub(gone);
        let mut held = Zeroizing::new(String::with_capacity(self.max * BYTES_PER_CHAR));
        held.push_str(kept);
        self.value = Held(held);
        self.put_caret(self.stop_from(caret));
    }

    /// Say why what is typed is no host's line, where nothing is said yet.
    fn say_what_is_wrong(&mut self) {
        let Some(line) = self.line.as_mut().filter(|line| line.refused.is_none()) else {
            return;
        };
        let value = self.value.as_str();
        let why = match host_line::read(value) {
            Err(why) if !value.is_empty() => Some(why),
            _ => None,
        };
        line.refused = why.map(Refused::Line);
    }

    /// The host's line, whole, with its opening part.
    pub(crate) fn whole_line(&self) -> Option<Zeroizing<String>> {
        self.line.as_ref()?.shown.as_ref()?;
        Some(host_line::whole(self.value.as_str()))
    }

    /// Why no line was taken, or what a host gave was not.
    pub(crate) fn refused(&self) -> Option<Refused> {
        match &self.given {
            Some(given) => given.refused,
            None => self.line.as_ref()?.refused,
        }
    }

    /// Whether a file can be chosen beside it.
    fn takes_a_file(&self) -> bool {
        self.line.is_some() || self.given.is_some()
    }

    /// What of the value is drawn: all of it, or of a long line or word the part with the caret.
    fn view(&self) -> Range<usize> {
        let stops: Vec<usize> = self.stops().collect();
        let count = stops.len() - 1;
        let drawn = match self.line {
            _ if self.given.is_some() => LINE_DRAWN,
            Some(_) => LINE_DRAWN,
            None if self.word && count > WORD_LONGEST => WORD_DRAWN,
            None => count,
        };
        if count <= drawn {
            return 0..self.value.as_str().len();
        }
        let caret = stops.iter().position(|s| *s >= self.caret);
        let first = caret.map_or(0, |at| at.saturating_sub(drawn / 2));
        let first = first.min(count - drawn);
        stops[first]..stops[first + drawn]
    }

    /// The byte offset in the value, or in the dots that hide it, of `drawn` in the line as it is
    /// drawn.
    fn undrawn(&self, drawn: usize) -> usize {
        match self.view().start {
            0 => drawn,
            start => start + drawn.saturating_sub(MORE.len()),
        }
    }

    fn compose(&mut self, text: &str, caret: Option<usize>) {
        let kept = printable(text);
        self.composing = (!kept.as_str().is_empty()).then(|| Composing {
            // The input method counts the characters that were dropped; the drawing does not.
            caret: caret.map(|at| {
                text.get(..at)
                    .map_or(kept.as_str().len(), |head| printable(head).as_str().len())
            }),
            text: kept,
        });
    }

    /// With something selected, Left and Right go to its start and its end, and Backspace and
    /// Delete take it out. While text is being composed only the input method's own events do
    /// anything: more of it, none of it, or text, which is it committed.
    fn key(&mut self, key: &PromptKey) {
        if self.composing.is_some() && !matches!(key, PromptKey::Composing(..) | PromptKey::Text(_))
        {
            return;
        }
        let edits = matches!(
            key,
            PromptKey::Text(_) | PromptKey::Backspace | PromptKey::Delete
        );
        if let Some(line) = &mut self.line {
            // A line that is whole is let go of from its end, and what is typed on does not
            // touch it.
            let kept = line.shown.is_some() && *key != PromptKey::Backspace;
            if kept || matches!(key, PromptKey::Composing(..)) {
                return;
            }
            if line.shown.is_some() {
                self.put_caret(self.value.as_str().len());
            }
        }
        let selected = self.selected();
        let any = !selected.is_empty();
        match key {
            PromptKey::Text(text) => {
                self.insert(text.as_str());
            }
            PromptKey::Composing(text, caret) => self.compose(text.as_str(), *caret),
            PromptKey::SelectAll => self.select_all(),
            PromptKey::Select(to) => self.caret = self.step(*to),
            PromptKey::Backspace | PromptKey::Delete if any => self.remove(selected),
            PromptKey::Left if any => self.put_caret(selected.start),
            PromptKey::Right if any => self.put_caret(selected.end),
            PromptKey::Backspace => self.remove(self.before(self.caret)..self.caret),
            PromptKey::Delete => self.remove(self.caret..self.after(self.caret)),
            PromptKey::Left => self.put_caret(self.step(Step::Left)),
            PromptKey::Right => self.put_caret(self.step(Step::Right)),
            PromptKey::Home => self.put_caret(self.step(Step::Home)),
            PromptKey::End => self.put_caret(self.step(Step::End)),
            _ => {}
        }
        if edits {
            self.read_line();
            if let Some(given) = &mut self.given {
                given.refused = None;
            }
        }
    }

    /// Put the caret at `drawn`, a byte offset into the line as it is drawn with the value
    /// hidden or not as `shown` says.
    fn click(&mut self, drawn: usize, shown: bool) {
        if self.given.is_some() {
            // Only some of its dots are drawn, and which they are is not to be seen.
            return self.put_caret(self.value.as_str().len());
        }
        let at = if self.masked && !shown {
            self.stops().nth(drawn / DOT.len())
        } else {
            self.stops().rev().find(|s| *s <= drawn)
        };
        self.put_caret(at.unwrap_or(self.value.as_str().len()));
    }

    /// Select the word that the character at `under` is in, with the caret at its end. `under` is a
    /// byte offset into the line as it is drawn. Spaces beside each other are a word too. Of a masked
    /// field it is all of it: where a word ends is not to be seen.
    fn select_word(&mut self, under: usize) {
        if self.masked {
            return self.select_all();
        }
        let mut words = self.value.as_str().split_word_bound_indices().rev();
        if let Some((start, word)) = words.find(|(start, _)| *start <= under) {
            let end = start + word.len();
            (self.anchor, self.caret) = (self.stop_from(start), self.stop_from(end));
        }
    }

    /// `text` as it is drawn: itself, or a dot for each character.
    fn face(&self, text: &str, shown: bool) -> String {
        if self.masked && !shown {
            DOT.repeat(text.graphemes(true).count())
        } else {
            crate::escaped(text)
        }
    }

    /// The field's markup: its label, and its well with the text and, when it has the focus,
    /// the caret, which is there and not drawn while any of the text is selected. A recovery word's
    /// is its number and its tile, marked where the word is `bad`.
    fn html(&self, number: usize, focus: Focus, shown: bool, bad: bool) -> String {
        let focused = focus == Focus::Field(number);
        let whole = self.line.as_ref().and_then(|line| line.shown.as_deref());
        let value = self.value.as_str();
        let view = self.view();
        let seen = |at: usize| at.clamp(view.start, view.end);
        let selected = seen(self.selected().start)..seen(self.selected().end);
        let typed = |text: &str, class: &str| {
            let face = self.face(text, shown);
            if face.is_empty() {
                face
            } else {
                format!("<span class=\"{class}\">{face}</span>")
            }
        };
        let caret = |hidden: bool| {
            let hidden = if hidden { " hidden" } else { "" };
            format!("<span class=\"caret{hidden}\" id=\"{CARET_ID}\"></span>")
        };
        let at_caret = match &self.composing {
            Some(c) => {
                let text = c.text.as_str();
                let (a, b) = c
                    .caret
                    .and_then(|at| text.split_at_checked(at))
                    .unwrap_or((text, ""));
                let part = |text: &str| {
                    let face = self.face(text, shown);
                    if face.is_empty() {
                        face
                    } else {
                        format!("<span class=\"composing\">{face}</span>")
                    }
                };
                format!("{}{}{}", part(a), caret(c.caret.is_none()), part(b))
            }
            None if focused => caret(!selected.is_empty()),
            None => String::new(),
        };
        let middle = match &self.composing {
            Some(_) => String::new(),
            None => typed(&value[selected.clone()], "typed selected"),
        };
        let (left, right) = if self.caret == self.selected().start {
            (at_caret, middle)
        } else {
            (middle, at_caret)
        };
        let hint = if value.is_empty() && self.composing.is_none() {
            // A line with nothing in it is laid out with no width, and the control beside it
            // would stand in its place.
            let hint = if self.hint.is_empty() {
                "\u{a0}"
            } else {
                &self.hint
            };
            format!("<span class=\"hint\">{}</span>", crate::escaped(hint))
        } else {
            String::new()
        };
        let show = if self.takes_a_file() {
            format!(
                "<div class=\"show{on}\" id=\"{ASIDE_ID}{number}\" role=\"button\">{says}</div>",
                on = if focus == Focus::Aside(number) {
                    " focused"
                } else {
                    ""
                },
                says = if whole.is_some() {
                    "Change"
                } else {
                    "Choose a file"
                },
            )
        } else if self.masked {
            format!("<div class=\"show\" id=\"{SHOW_ID}{number}\" role=\"button\">Show</div>")
        } else {
            String::new()
        };
        let more = |is: bool| if is { MORE } else { "" };
        let line = match whole {
            Some(whole) => typed(whole, "typed"),
            None => format!(
                "{before}{head}{left}{right}{tail}{after}{hint}",
                before = more(view.start > 0),
                head = typed(&value[view.start..selected.start], "typed"),
                tail = typed(&value[selected.end..view.end], "typed"),
                after = more(view.end < value.len()),
            ),
        };
        if self.word {
            return format!(
                "<div class=\"word{on}{bad}\" id=\"{FIELD_ID}{number}\">\
                 <span class=\"number\">{n}</span>\
                 <div class=\"line\" id=\"{LINE_ID}{number}\">{line}</div></div>",
                on = if focused { " at" } else { "" },
                bad = if bad { " bad" } else { "" },
                n = number + 1,
            );
        }
        let label = match crate::escaped(&self.label) {
            label if label.is_empty() => label,
            label => format!("<p class=\"label\">{label}</p>"),
        };
        format!(
            "<div class=\"field\">{label}\
             <div class=\"well{on}\" id=\"{FIELD_ID}{number}\">\
             <div class=\"line\" id=\"{LINE_ID}{number}\">{line}</div>\
             {show}</div></div>",
            on = if focused { " on" } else { "" },
        )
    }
}

/// What has the focus: a field by its number, or one of the buttons after them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Focus {
    /// Nothing, until Tab: where a prompt with no field starts.
    Nowhere,
    Field(usize),
    /// The control beside a host's line, or what a host gave, by the field's number.
    Aside(usize),
    /// One of the choices under the fields, by its number.
    Choice(usize),
    Decline,
    Act,
    /// The text button under them.
    Way,
}

/// What a key or a press asked of the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    Nothing,
    /// The button that declines.
    Decline,
    /// Escape.
    Escape,
    /// Pick the file that holds the host's line.
    File,
    /// One of the choices, by its number.
    Choice(usize),
    /// The text button under the others.
    Way,
    /// Answer with what the fields hold. Whether they hold an answer is the prompt's to say.
    Act,
}

/// A press in a field: which one, where in the document, and when.
struct Click {
    field: usize,
    at: (f32, f32),
    when: f64,
}

/// Whether a press at `next` is the second of a double click that began with one at `first`, each
/// where it was and when.
pub(crate) fn doubles(first: ((f32, f32), f64), next: ((f32, f32), f64)) -> bool {
    let (within, apart) = DOUBLE_CLICK;
    next.1 - first.1 < within
        && (first.0 .0 - next.0 .0).abs() <= apart
        && (first.0 .1 - next.0 .1).abs() <= apart
}

impl Click {
    /// Whether `next` is the second press of a double click that began with this one.
    fn is_doubled_by(&self, next: &Self) -> bool {
        self.field == next.field && doubles((self.at, self.when), (next.at, next.when))
    }
}

/// **The fields of one prompt, in order, and its buttons.** It holds which of them has the
/// focus, and whether a masked field is being shown.
pub(crate) struct Form {
    fields: Vec<Field>,
    /// How many choices are under the fields, which the card draws.
    choices: usize,
    focus: Focus,
    /// Whether there is a button that declines beside the one that acts.
    declines: bool,
    /// Whether there is a button that acts. Where there is none a choice is the answer.
    acts: bool,
    /// Whether there is a text button under it.
    way: bool,
    /// The fields are the recovery words.
    words: Option<words::Words>,
    /// The masked field whose control is held down.
    shown: Option<usize>,
    /// The last press that put a caret in a field, until another makes it a double click.
    clicked: Option<Click>,
    /// What became of the last ask to save the host file ([`crate::host_file_save`]).
    saved: Option<Result<String, NotSaved>>,
    revision: u64,
}

impl Form {
    /// The first field has the focus. With no field nothing has: the key that answered one
    /// prompt, pressed twice, does not answer the next.
    pub(crate) fn new(fields: Vec<Field>) -> Self {
        Self {
            focus: if fields.is_empty() {
                Focus::Nowhere
            } else {
                Focus::Field(0)
            },
            fields,
            choices: 0,
            declines: true,
            acts: true,
            way: false,
            words: None,
            shown: None,
            clicked: None,
            saved: None,
            revision: 0,
        }
    }

    /// The same with one button, the one that acts.
    pub(crate) fn only_acts(self) -> Self {
        Self {
            declines: false,
            ..self
        }
    }

    /// No field, this many choices, each of which answers by itself, and the button that declines.
    pub(crate) fn of_choices(choices: usize) -> Self {
        Self {
            choices,
            acts: false,
            ..Self::new(Vec::new())
        }
    }

    /// There are this many choices under the fields.
    pub(crate) fn set_choices(&mut self, choices: usize) {
        self.choices = choices;
    }

    /// The same with a text button under the others.
    pub(crate) fn with_a_way(self) -> Self {
        Self { way: true, ..self }
    }

    pub(crate) fn field(&self, number: usize) -> Option<&Field> {
        self.fields.get(number)
    }

    pub(crate) fn focus(&self) -> Focus {
        self.focus
    }

    /// Put the focus on `focus`, or nowhere until Tab.
    pub(crate) fn focus_on(&mut self, focus: Focus) {
        self.revision += 1;
        self.set_focus(focus);
    }

    /// The field that has the focus: its number, and whether it is typed with no input method, as a
    /// masked one is, a host's line, which is letters and digits, and a recovery word.
    pub(crate) fn focused(&self) -> Option<(usize, bool)> {
        match self.focus {
            Focus::Field(n) => self
                .fields
                .get(n)
                .map(|f| (n, f.masked || f.word || f.line.is_some())),
            _ => None,
        }
    }

    /// A number that is another one whenever the form may be drawn differently, so that the
    /// document is rebuilt without anything keeping a copy of what was typed to compare.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    fn focused_mut(&mut self) -> Option<&mut Field> {
        match self.focus {
            Focus::Field(n) => self.fields.get_mut(n),
            _ => None,
        }
    }

    /// Text still being composed is dropped where the focus leaves it, and nothing there stays
    /// selected.
    fn set_focus(&mut self, focus: Focus) {
        if focus != self.focus {
            if let Some(field) = self.focused_mut() {
                field.composing = None;
                field.put_caret(field.caret);
            }
            self.focus = focus;
        }
    }

    /// Let go of text that is being composed: the field is as it stood before it. Every act that
    /// answers with the fields, or ends the prompt, does this first.
    pub(crate) fn cancel_composing(&mut self) {
        self.revision += 1;
        if let Some(field) = self.focused_mut() {
            field.composing = None;
        }
    }

    /// The act was pressed: where a host's line is not whole, the card says so.
    fn act(&mut self) -> Said {
        for field in &mut self.fields {
            field.say_what_is_wrong();
        }
        Said::Act
    }

    /// The control beside field `n` was pressed: a line that is whole is let go of, and where there
    /// is none a file is asked for.
    fn aside(&mut self, n: usize) -> Said {
        self.revision += 1;
        let Some(field) = self.fields.get(n).filter(|f| f.takes_a_file()) else {
            return Said::Nothing;
        };
        if field.line.as_ref().is_none_or(|line| line.shown.is_none()) {
            return Said::File;
        }
        self.empty_line(n, None);
        Said::Nothing
    }

    fn empty_line(&mut self, n: usize, refused: Option<Refused>) {
        if let Some(field) = self.fields.get_mut(n) {
            let label = std::mem::take(&mut field.label);
            *field = Field::host_line(label, refused);
        }
        self.set_focus(Focus::Field(n));
    }

    /// The host file was saved in the folder of this name, or why it was not.
    pub(crate) fn host_file_saved(&mut self, saved: Result<String, NotSaved>) {
        self.revision += 1;
        self.saved = Some(saved);
    }

    /// What became of the last ask to save the host file.
    pub(crate) fn saved(&self) -> Option<&Result<String, NotSaved>> {
        self.saved.as_ref()
    }

    /// The host's line from a file, or why there is none, in the place of what was typed.
    pub(crate) fn take_line(&mut self, read: Result<Held, Refused>) {
        self.revision += 1;
        let Some(n) = self.fields.iter().position(Field::takes_a_file) else {
            return;
        };
        if let Some(given) = &mut self.fields[n].given {
            match read {
                Ok(line) => {
                    self.fields[n].paste(line.as_str());
                    self.set_focus(Focus::Field(n));
                }
                // An invite is taken here, and is read from no file.
                Err(Refused::Line(LineRefusal::AnotherKind)) => {
                    given.refused = Some(Refused::NotAHostFile);
                }
                Err(why) => given.refused = Some(why),
            }
            return;
        }
        match read {
            Ok(line) => {
                self.empty_line(n, None);
                self.fields[n].paste(line.as_str());
            }
            Err(why) => {
                if let Some(line) = &mut self.fields[n].line {
                    line.refused = Some(why);
                }
            }
        }
    }

    fn step(&self, back: bool) -> Focus {
        let stops = |(n, field): (usize, &Field)| {
            let aside = field.takes_a_file().then_some(Focus::Aside(n));
            std::iter::once(Focus::Field(n)).chain(aside)
        };
        let order: Vec<Focus> = self
            .fields
            .iter()
            .enumerate()
            .flat_map(stops)
            .chain((0..self.choices).map(Focus::Choice))
            .chain(self.declines.then_some(Focus::Decline))
            .chain(self.acts.then_some(Focus::Act))
            .chain(self.way.then_some(Focus::Way))
            .collect();
        let at = order.iter().position(|f| *f == self.focus);
        order[match (at, back) {
            (Some(at), false) => (at + 1) % order.len(),
            (Some(at), true) => (at + order.len() - 1) % order.len(),
            (None, false) => 0,
            (None, true) => order.len() - 1,
        }]
    }

    /// **A key.** Tab and Shift+Tab move the focus round the fields and the buttons. Enter in a
    /// field goes to the next, and in the last field acts; Enter or a space on a button presses
    /// it; Escape is the prompt's to read. Every other key is the focused field's.
    pub(crate) fn key(&mut self, key: &PromptKey) -> Said {
        if matches!(key, PromptKey::Other) {
            return Said::Nothing;
        }
        self.revision += 1;
        if matches!(key, PromptKey::Enter | PromptKey::Escape) {
            self.cancel_composing();
        }
        self.paste_was_read();
        if let (Some(_), Focus::Field(n)) = (&self.words, self.focus) {
            if self.word_key(n, key) {
                return Said::Nothing;
            }
        }
        let pressed = match key {
            PromptKey::Enter => true,
            PromptKey::Text(text) => text.as_str() == " ",
            _ => false,
        };
        match (key, self.focus) {
            (PromptKey::Escape, _) => return Said::Escape,
            (PromptKey::Tab { back }, _) => self.set_focus(self.step(*back)),
            (_, Focus::Decline) if pressed => return Said::Decline,
            (_, Focus::Act) if pressed => return self.act(),
            (_, Focus::Way) if pressed => return Said::Way,
            (_, Focus::Aside(n)) if pressed => return self.aside(n),
            (_, Focus::Choice(n)) if pressed => return Said::Choice(n),
            (PromptKey::Enter, Focus::Field(n)) if n + 1 == self.fields.len() => {
                return self.act();
            }
            (PromptKey::Enter, Focus::Field(_)) => self.set_focus(self.step(false)),
            _ => {
                if let Some(field) = self.focused_mut() {
                    field.key(key);
                }
            }
        }
        Said::Nothing
    }

    /// Put the clipboard's text at the focused field's caret, or in place of what is selected. While
    /// text is being composed there it does nothing, as any key.
    pub(crate) fn paste(&mut self, text: &str) {
        self.revision += 1;
        if self.words.is_some() {
            return self.paste_words(text);
        }
        let field = self.focused_mut();
        if let Some(field) = field.filter(|field| field.composing.is_none()) {
            field.paste(text);
        }
    }

    /// **A press at `(x, y)`** in `doc`, which was built from [`Self::html`], at `now`, in seconds. A
    /// button is pressed; a field takes the focus with its caret at the press, and the second press
    /// of a double click selects the word there; a masked field's control shows what was typed until
    /// [`Self::released`].
    pub(crate) fn press(&mut self, doc: &BaseDocument, x: f32, y: f32, now: f64) -> Said {
        let mut at = doc.hit(x, y).map(|hit| hit.node_id);
        while let Some(node) = at.and_then(|id| doc.get_node(id)) {
            let id = node
                .attrs()
                .and_then(|attrs| attrs.iter().find(|a| a.name.local.as_ref() == "id"))
                .map_or("", |a| a.value.as_ref());
            let fields = self.fields.len();
            let number = |prefix: &str| {
                id.strip_prefix(prefix)
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| *n < fields)
            };
            if [PROMPT_DECLINE_ID, PROMPT_ACT_ID, PROMPT_WAY_ID].contains(&id) {
                self.cancel_composing();
            }
            if id == PROMPT_DECLINE_ID {
                return Said::Decline;
            } else if id == PROMPT_ACT_ID {
                return self.act();
            } else if id == PROMPT_WAY_ID {
                return Said::Way;
            } else if let Some(n) = id
                .strip_prefix(PROMPT_CHOICE_ID)
                .and_then(|n| n.parse().ok())
                .filter(|n| *n < self.choices)
            {
                self.cancel_composing();
                return Said::Choice(n);
            } else if let Some(n) = number(ASIDE_ID) {
                return self.aside(n);
            } else if let Some(n) = number(SHOW_ID) {
                self.revision += 1;
                self.set_focus(Focus::Field(n));
                self.shown = Some(n);
                return Said::Nothing;
            } else if let Some(n) = number(FIELD_ID) {
                let click = Click {
                    field: n,
                    at: (x, y),
                    when: now,
                };
                let first = self.clicked.take();
                let double = first.is_some_and(|first| first.is_doubled_by(&click));
                self.revision += 1;
                self.set_focus(Focus::Field(n));
                if self.fields[n].composing.is_some() {
                    // The input method has the caret.
                } else if double {
                    let under = self.fields[n].undrawn(character_at(doc, n, x, y));
                    self.fields[n].select_word(under);
                } else {
                    let shown = self.shown == Some(n);
                    let at = self.fields[n].undrawn(offset_at(doc, n, x, y));
                    self.fields[n].click(at, shown);
                    self.clicked = Some(click);
                }
                return Said::Nothing;
            }
            at = node.parent;
        }
        Said::Nothing
    }

    /// The button came up, or the pointer or the keyboard went elsewhere: nothing is shown.
    /// Whether anything was.
    pub(crate) fn released(&mut self) -> bool {
        let was = self.shown.take().is_some();
        self.revision += u64::from(was);
        was
    }

    /// Every field's markup, in order.
    pub(crate) fn html(&self) -> String {
        let bad = self.words.as_ref().and_then(words::Words::bad);
        let fields = self.fields.iter().enumerate();
        let fields: String = fields
            .map(|(n, field)| field.html(n, self.focus, self.shown == Some(n), bad == Some(n)))
            .collect();
        match self.words {
            Some(_) => format!("<div class=\"words\">{fields}</div>"),
            None => fields,
        }
    }

    /// Where the caret is drawn in `doc`, as `(x, y, width, height)`. `None` when no field has
    /// the focus.
    pub(crate) fn caret(&self, doc: &BaseDocument) -> Option<(f64, f64, f64, f64)> {
        self.focused()?;
        let node = doc.get_node(doc.query_selector(&format!("#{CARET_ID}")).ok()??)?;
        let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
        Some((
            f64::from(at.x),
            f64::from(at.y),
            f64::from(size.width),
            f64::from(size.height),
        ))
    }
}

/// The byte offset, in field `n`'s line as it is drawn, nearest to `(x, y)`.
fn offset_at(doc: &BaseDocument, n: usize, x: f32, y: f32) -> usize {
    line_at(doc, n, x, y)
        .and_then(|(line, x, y)| line.text_offset_at_point(x, y))
        .unwrap_or(0)
}

/// The byte offset, in field `n`'s line as it is drawn, of the character under `(x, y)`, or of the
/// one nearest to it.
fn character_at(doc: &BaseDocument, n: usize, x: f32, y: f32) -> usize {
    line_at(doc, n, x, y)
        .and_then(|(line, x, y)| {
            let layout = &line.element_data()?.inline_layout_data.as_ref()?.layout;
            let scale = layout.scale();
            let (character, _) = Cluster::from_point(layout, x * scale, y * scale)?;
            Some(character.text_range().start)
        })
        .unwrap_or(0)
}

/// Field `n`'s line, and where `(x, y)` is in it.
fn line_at(doc: &BaseDocument, n: usize, x: f32, y: f32) -> Option<(&Node, f32, f32)> {
    let line = doc.query_selector(&format!("#{LINE_ID}{n}")).ok()??;
    let line = doc.get_node(line)?;
    let at = line.absolute_position(0.0, 0.0);
    Some((line, x - at.x, y - at.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> PromptKey {
        PromptKey::Text(t.into())
    }

    fn one(field: Field, typed: &str) -> Form {
        let mut form = Form::new(vec![field]);
        form.key(&text(typed));
        form
    }

    fn name(max: usize) -> Field {
        Field::plain("Name", "sam", max)
    }

    fn value(form: &Form, n: usize) -> &str {
        form.field(n).unwrap().value().as_str()
    }

    fn keys(form: &mut Form, keys: &[PromptKey]) {
        for key in keys {
            assert_eq!(form.key(key), Said::Nothing);
        }
    }

    /// The caret moves by what a person sees as one character: an accent of its own, a family
    /// and a flag are one each.
    #[test]
    fn the_caret_moves_and_deletes_by_whole_characters() {
        use PromptKey::*;
        let (e, family, flag) = ("e\u{301}", "👩‍👩‍👧", "🇫🇷");
        let mut form = one(name(FIELD_MAX), &format!("a{e}{family}{flag}z"));

        keys(&mut form, &[Left, Backspace, text("1")]);
        assert_eq!(value(&form, 0), format!("a{e}{family}1z"));
        keys(&mut form, &[Left, Left, Left, text("2")]);
        assert_eq!(value(&form, 0), format!("a2{e}{family}1z"));
        keys(&mut form, &[Delete, Right, Delete]);
        assert_eq!(value(&form, 0), format!("a2{family}z"));
        keys(&mut form, &[Home, Left, Backspace, text("3"), Delete]);
        assert_eq!(value(&form, 0), format!("32{family}z"));
        keys(&mut form, &[End, Right, Delete, Backspace, text("4")]);
        assert_eq!(value(&form, 0), format!("32{family}4"));
        // An accent typed after its letter joins it, and the caret stands past both.
        keys(&mut form, &[Home, text("e"), text("\u{301}"), Backspace]);
        assert_eq!(value(&form, 0), format!("32{family}4"));
    }

    /// In a field that was typed in, plain or masked, and what does not fit in its place leaves it.
    #[test]
    fn select_all_selects_the_whole_field() {
        use PromptKey::*;
        let selected = |form: &Form| form.html().contains("typed selected");
        for field in [name(4), Field::masked("Passphrase", 4)] {
            let mut form = one(field, "abc");
            assert!(!selected(&form));
            keys(&mut form, &[Left, SelectAll]);
            assert!(selected(&form));
            form.paste("defgh");
            form.paste("\n");
            assert_eq!(value(&form, 0), "abc");
            assert!(selected(&form));
            form.paste("defg");
            assert_eq!(value(&form, 0), "defg");
            assert!(!selected(&form));
            keys(&mut form, &[SelectAll, Tab { back: false }]);
            assert!(!selected(&form), "the focus is elsewhere");
            keys(&mut form, &[Tab { back: true }, SelectAll, Delete]);
            assert_eq!(value(&form, 0), "");
            keys(&mut form, &[SelectAll]);
            assert!(
                form.fields[0].selected().is_empty(),
                "there is nothing to select"
            );
            // Text being composed is the input method's.
            keys(
                &mut form,
                &[text("a"), Composing("b".into(), None), SelectAll],
            );
            assert!(!selected(&form));
        }
    }

    /// What is drawn as selected in the field that has the focus.
    fn chosen(form: &Form) -> &str {
        let (n, _) = form.focused().unwrap();
        let field = &form.fields[n];
        &field.value.as_str()[field.selected()]
    }

    /// **Shift with an arrow, Home or End selects from where the caret was**, by whole characters,
    /// either way. What is typed, pasted or composed goes in its place, Backspace and Delete take it
    /// out, and a key that moves the caret drops it.
    #[test]
    fn shift_and_an_arrow_select_from_the_caret() {
        use PromptKey::*;
        let family = "👩‍👩‍👧";
        let whole = format!("ab{family}cd");
        // The caret is after the family.
        let at_the_middle = || {
            let mut form = one(name(FIELD_MAX), &whole);
            keys(&mut form, &[Left, Left]);
            form
        };
        for (steps, selects) in [
            (&[Step::Left][..], family),
            (&[Step::Left, Step::Left], &format!("b{family}")),
            (&[Step::Left, Step::Right], ""),
            (&[Step::Left, Step::Right, Step::Right], "c"),
            (&[Step::Home], &format!("ab{family}")),
            (&[Step::End], "cd"),
            (&[Step::Home, Step::End, Step::End, Step::Right], "cd"),
        ] {
            let mut form = at_the_middle();
            keys(
                &mut form,
                &steps.iter().copied().map(Select).collect::<Vec<_>>(),
            );
            assert_eq!(chosen(&form), selects, "{steps:?}");
            let drawn = format!("<span class=\"typed selected\">{selects}</span>");
            assert_eq!(form.html().contains(&drawn), !selects.is_empty());
            assert_eq!(form.html().contains("caret hidden"), !selects.is_empty());
        }
        let back = [Select(Step::Left), Select(Step::Left)];
        for (key, then) in [
            (text("1"), "a1cd".to_owned()),
            (Backspace, "acd".to_owned()),
            (Delete, "acd".to_owned()),
            (Left, whole.clone()),
            (Right, whole.clone()),
            (Home, whole.clone()),
            (End, whole.clone()),
        ] {
            let mut form = at_the_middle();
            keys(&mut form, &back);
            keys(&mut form, &[key]);
            assert_eq!((value(&form, 0), chosen(&form)), (&then[..], ""));
        }
        // Composed text is drawn in its place, and takes it once it is committed. One that is cancelled
        // leaves it.
        let mut form = at_the_middle();
        keys(&mut form, &back);
        keys(&mut form, &[Composing("に".into(), None)]);
        assert!(!form.html().contains(family) && form.html().contains(">に<"));
        assert_eq!(value(&form, 0), whole);
        keys(&mut form, &[Composing("".into(), None)]);
        assert_eq!(chosen(&form), format!("b{family}"));
        assert!(form.html().contains("typed selected"));
        keys(&mut form, &[Composing("に".into(), None), text("日")]);
        assert_eq!(value(&form, 0), "a日cd");
        // Left goes to the start of what was selected, and Right to its end.
        for (key, then) in [
            (Left, format!("a.b{family}cd")),
            (Right, format!("ab{family}.cd")),
        ] {
            let mut form = at_the_middle();
            keys(&mut form, &back);
            keys(&mut form, &[key, text(".")]);
            assert_eq!(value(&form, 0), then);
        }
        // What does not fit in its place leaves it, and the rest counts.
        let mut form = one(name(4), "abcd");
        keys(&mut form, &back);
        form.paste("123");
        assert_eq!((value(&form, 0), chosen(&form)), ("abcd", "cd"));
        form.paste("12");
        assert_eq!(value(&form, 0), "ab12");
        assert_eq!(form.fields[0].value.0.capacity(), 4 * BYTES_PER_CHAR);
        // Text being composed is the input method's.
        keys(
            &mut form,
            &[Composing("b".into(), None), Select(Step::Home)],
        );
        assert_eq!(chosen(&form), "");
        // A masked field draws dots for it, and tells nothing of them.
        let mut form = one(Field::masked("Passphrase", FIELD_MAX), "secret");
        keys(&mut form, &back);
        assert!(form
            .html()
            .contains("<span class=\"typed selected\">••</span>"));
        assert!(!form.html().contains("secr"));
    }

    /// **While text is being composed nothing but the input method changes the field**: no key, no paste
    /// and no press. An act cancels it first, and committed it goes in the place of what was selected,
    /// once.
    #[test]
    fn while_text_is_composed_the_field_takes_nothing_else() {
        use PromptKey::*;
        let composing = || {
            let mut form = one(name(FIELD_MAX), "abcd");
            keys(&mut form, &[Left, Select(Step::Left), Select(Step::Left)]);
            keys(&mut form, &[Composing("に".into(), None)]);
            form
        };
        let as_before = |form: &Form| (value(form, 0), chosen(form)) == ("abcd", "bc");
        let mut form = composing();
        for key in [
            Backspace,
            Delete,
            Left,
            Right,
            Home,
            End,
            SelectAll,
            Select(Step::Home),
        ] {
            keys(&mut form, std::slice::from_ref(&key));
            assert!(as_before(&form), "{key:?}");
            assert!(form.html().contains("composing"), "{key:?}");
        }
        form.paste("x");
        let doc = laid_out(&form);
        let (x, y, _, h) = rect(&doc.inner(), &format!("{LINE_ID}0"));
        for now in [1.0, 1.1] {
            form.press(&doc.inner(), x + 1.0, y + h / 2.0, now);
        }
        assert!(as_before(&form) && form.html().contains("composing"));
        keys(&mut form, &[text("日")]);
        assert_eq!((value(&form, 0), chosen(&form)), ("a日d", ""));
        keys(&mut form, &[text("本")]);
        assert_eq!(value(&form, 0), "a日本d");

        for (key, said) in [(Enter, Said::Act), (Escape, Said::Escape)] {
            let mut form = composing();
            assert_eq!(form.key(&key), said);
            assert!(as_before(&form) && !form.html().contains("composing"));
        }
        for (id, said) in [
            (PROMPT_ACT_ID, Said::Act),
            (PROMPT_DECLINE_ID, Said::Decline),
        ] {
            let mut form = composing();
            let doc = laid_out(&form);
            let (x, y, w, h) = rect(&doc.inner(), id);
            let pressed = form.press(&doc.inner(), x + w / 2.0, y + h / 2.0, 0.0);
            assert_eq!(pressed, said);
            assert!(as_before(&form) && !form.html().contains("composing"));
        }
    }

    /// **A double click selects the word that the character under it is in**, wherever on it, and all of
    /// a masked field. Two presses that are apart, or not soon after each other, are two.
    #[test]
    fn a_double_click_selects_the_word() {
        let step = advance();
        let typed = "My old, 日本 e\u{301}t";
        let press = |form: &mut Form, x: f32, now: f64| {
            let doc = laid_out(form);
            let (left, y, _, h) = rect(&doc.inner(), &format!("{LINE_ID}0"));
            let said = form.press(&doc.inner(), left + x, y + h / 2.0, now);
            assert_eq!(said, Said::Nothing);
        };
        // Each letter from its left edge to its right.
        for (letter, selects) in [
            (0.1, "My"),
            (1.9, "My"),
            (2.1, " "),
            (2.9, " "),
            (3.1, "old"),
            (5.9, "old"),
            (6.1, ","),
        ] {
            let mut form = one(name(FIELD_MAX), typed);
            for now in [1.0, 1.4] {
                assert_eq!(chosen(&form), "");
                press(&mut form, letter * step, now);
            }
            assert_eq!(chosen(&form), selects, "a press at {letter}");
            // A third is a click again.
            press(&mut form, letter * step, 1.5);
            assert_eq!(chosen(&form), "");
        }
        // Past the end it is the last one, whose accent is a part of it.
        let mut form = one(name(FIELD_MAX), typed);
        press(&mut form, 30.0 * step, 1.0);
        press(&mut form, 30.0 * step, 1.1);
        assert_eq!(chosen(&form), "e\u{301}t");
        form.key(&text("x"));
        assert_eq!(value(&form, 0), "My old, 日本 x");

        for (x, now) in [(0.5 * step, 1.6), (0.5 * step + 3.0, 1.1)] {
            let mut form = one(name(FIELD_MAX), typed);
            press(&mut form, 0.5 * step, 1.0);
            press(&mut form, x, now);
            assert_eq!(chosen(&form), "");
        }
        let mut masked = one(Field::masked("Passphrase", FIELD_MAX), "two words");
        press(&mut masked, 0.5 * step, 1.0);
        press(&mut masked, 0.5 * step, 1.1);
        assert_eq!(chosen(&masked), "two words");
        // A word can start inside a character: this sign is one with the letter after it.
        let mut form = one(name(FIELD_MAX), "x \u{600}アイ");
        form.fields[0].select_word(4);
        assert_eq!(chosen(&form), "イ");
        let mut empty = one(name(FIELD_MAX), "");
        press(&mut empty, 0.5 * step, 1.0);
        press(&mut empty, 0.5 * step, 1.1);
        assert_eq!(chosen(&empty), "");
    }

    #[test]
    fn a_paste_drops_line_breaks_and_control_characters() {
        let mut form = one(name(FIELD_MAX), "ab");
        form.key(&PromptKey::Left);
        form.paste("1\r\n2\t3\u{7}\u{2028}4\u{85} 5");
        assert_eq!(value(&form, 0), "a1234 5b");
        form.key(&text("6"));
        assert_eq!(value(&form, 0), "a1234 56b", "the caret follows the paste");
    }

    /// Past the cap nothing goes in, and a paste that does not fit whole does not go in at all.
    #[test]
    fn past_the_cap_typing_and_paste_do_nothing() {
        let mut form = one(name(4), "e\u{301}bc");
        form.paste("de");
        assert_eq!(value(&form, 0), "e\u{301}bc");
        form.paste("d");
        assert_eq!(value(&form, 0), "e\u{301}bcd");
        keys(&mut form, &[text("x"), PromptKey::Home, text("x")]);
        assert_eq!(value(&form, 0), "e\u{301}bcd");
        // One character of endless accents has an end too, and the buffer never moves.
        for _ in 0..200 {
            form.key(&text("\u{301}"));
        }
        assert!(value(&form, 0).len() <= 4 * BYTES_PER_CHAR);
        assert_eq!(form.fields[0].value.0.capacity(), 4 * BYTES_PER_CHAR);
    }

    /// Composed text is drawn at the caret, underlined, and is no part of the value until it is
    /// committed.
    #[test]
    fn composed_text_is_drawn_and_typed_only_when_committed() {
        let mut form = one(name(FIELD_MAX), "ab");
        let compose = |t: &str, at| PromptKey::Composing(t.into(), at);
        keys(&mut form, &[PromptKey::Left, compose("にほ", Some(3))]);
        assert_eq!(value(&form, 0), "ab");
        let html = form.html();
        let caret = format!("<span class=\"caret\" id=\"{CARET_ID}\"></span>");
        assert!(
            html.contains(&format!(
                "<span class=\"typed\">a</span><span class=\"composing\">に</span>{caret}\
                 <span class=\"composing\">ほ</span><span class=\"typed\">b</span>"
            )),
            "{html}"
        );
        // An input method may hide its caret, or name a place inside a character.
        keys(&mut form, &[compose("にほ", None)]);
        assert!(form.html().contains("caret hidden"));
        keys(&mut form, &[compose("にほ", Some(1))]);
        assert!(form.html().contains("にほ"));
        keys(&mut form, &[compose("", None)]);
        assert!(!form.html().contains("composing"));
        keys(&mut form, &[compose("にほ", Some(6)), text("日本")]);
        assert_eq!(value(&form, 0), "a日本b");
        assert!(!form.html().contains("composing"));
    }

    fn two() -> Form {
        Form::new(vec![
            name(FIELD_MAX),
            Field::masked("Passphrase", FIELD_MAX),
        ])
    }

    #[test]
    fn tab_moves_the_focus_and_enter_answers_from_the_last_field_or_a_button() {
        let (tab, back) = (
            PromptKey::Tab { back: false },
            PromptKey::Tab { back: true },
        );
        let mut form = two();
        for to in [Focus::Field(1), Focus::Decline, Focus::Act, Focus::Field(0)] {
            keys(&mut form, std::slice::from_ref(&tab));
            assert_eq!(form.focus(), to);
        }
        for to in [Focus::Act, Focus::Decline, Focus::Field(1), Focus::Field(0)] {
            keys(&mut form, std::slice::from_ref(&back));
            assert_eq!(form.focus(), to);
        }
        // What is typed goes to the field that has the focus, and its caret stays its own.
        keys(&mut form, &[text("ab"), PromptKey::Left, PromptKey::Enter]);
        assert_eq!(form.focus(), Focus::Field(1), "Enter goes to the next");
        keys(&mut form, &[text("cd"), back, text("x")]);
        assert_eq!((value(&form, 0), value(&form, 1)), ("axb", "cd"));
        keys(&mut form, std::slice::from_ref(&tab));
        assert_eq!(form.key(&PromptKey::Enter), Said::Act);
        // On a button, Enter and a space press it and nothing is typed.
        for (press, said) in [(&tab, Said::Decline), (&tab, Said::Act)] {
            keys(&mut form, &[press.clone(), text("y")]);
            assert_eq!(form.key(&PromptKey::Enter), said);
            assert_eq!(form.key(&text(" ")), said);
        }
        assert_eq!((value(&form, 0), value(&form, 1)), ("axb", "cd"));
        assert_eq!(form.key(&PromptKey::Escape), Said::Escape);
    }

    /// A prompt with no field answers no key until Tab has gone to a button, and Tab goes round
    /// the buttons there are.
    #[test]
    fn with_no_field_nothing_has_the_focus_until_tab() {
        let tab = |back| PromptKey::Tab { back };
        for back in [false, true] {
            let mut form = Form::new(Vec::new()).only_acts();
            keys(&mut form, &[PromptKey::Enter, text(" "), text("x")]);
            assert_eq!(form.focus(), Focus::Nowhere);
            keys(&mut form, &[tab(back), tab(back)]);
            assert_eq!(form.focus(), Focus::Act);
            assert_eq!(form.key(&PromptKey::Enter), Said::Act);
        }
        let mut form = Form::new(Vec::new());
        for to in [Focus::Decline, Focus::Act, Focus::Decline] {
            keys(&mut form, &[tab(false)]);
            assert_eq!(form.focus(), to);
        }
    }

    #[test]
    fn text_being_composed_does_not_follow_the_focus() {
        let mut form = two();
        keys(
            &mut form,
            &[
                PromptKey::Composing("に".into(), Some(3)),
                PromptKey::Tab { back: false },
            ],
        );
        assert!(!form.html().contains("composing"));
    }

    fn card(form: &Form) -> String {
        crate::prompt_html(
            &kotton_wire::PlatformPrompt::RemoveOperator { name: "sam".into() },
            form,
            crate::Theme::Dark,
            crate::Contrast::Standard,
        )
    }

    const SIZE: (u32, u32) = (640, 520);

    fn laid_out(form: &Form) -> Box<dyn blitz_dom::Document> {
        let mut doc = crate::document_at(&card(form), SIZE, 1.0);
        doc.inner_mut().resolve(0.0);
        doc
    }

    /// Where element `id` is: its corner and its size.
    fn rect(doc: &BaseDocument, id: &str) -> (f32, f32, f32, f32) {
        let node = doc.query_selector(&format!("#{id}")).unwrap().unwrap();
        let node = doc.get_node(node).unwrap();
        let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
        (at.x, at.y, size.width, size.height)
    }

    /// The width of one character of the field's own monospaced face, read off the caret.
    fn advance() -> f32 {
        let at = |t: &str| {
            let form = one(name(FIELD_MAX), t);
            let doc = laid_out(&form);
            let caret = form.caret(&doc.inner()).unwrap().0;
            caret as f32
        };
        (at("aaaaaaaaaa") - at("")) / 10.0
    }

    /// A click takes the focus and puts the caret between the two characters nearest to it, in
    /// a masked field as in a plain one; past the end of the text it is the end.
    #[test]
    fn a_click_places_the_caret_and_takes_the_focus() {
        let step = advance();
        assert!(step > 4.0, "{step}");
        let mut form = two();
        keys(
            &mut form,
            &[
                text("abéde"),
                PromptKey::Tab { back: false },
                text("vwéyz"),
                PromptKey::Tab { back: false },
            ],
        );
        for n in [0, 1] {
            let doc = laid_out(&form);
            let inner = doc.inner();
            let (x, y, _, h) = rect(&inner, &format!("{LINE_ID}{n}"));
            let mid = y + h / 2.0;
            for (press, at) in [(x + 3.2 * step, 4), (x + 2.8 * step, 4), (x - 6.0, 0)] {
                assert_eq!(form.press(&inner, press, mid, 0.0), Said::Nothing);
                assert_eq!(form.focus(), Focus::Field(n));
                assert_eq!(form.fields[n].caret, at, "field {n}, a press at {press}");
            }
            form.press(&inner, x + 20.0 * step, mid, 0.0);
            assert_eq!(form.fields[n].caret, 6);
        }
        // An empty field's hint is not text to stand in.
        let mut empty = two();
        let doc = laid_out(&empty);
        let (x, y, _, h) = rect(&doc.inner(), &format!("{LINE_ID}0"));
        empty.press(&doc.inner(), x + 2.8 * step, y + h / 2.0, 0.0);
        assert_eq!(empty.fields[0].caret, 0);
        // The two buttons, and the ground.
        for (id, said) in [
            (PROMPT_DECLINE_ID, Said::Decline),
            (PROMPT_ACT_ID, Said::Act),
        ] {
            let (x, y, w, h) = rect(&doc.inner(), id);
            assert_eq!(
                empty.press(&doc.inner(), x + w / 2.0, y + h / 2.0, 0.0),
                said
            );
        }
        assert_eq!(empty.press(&doc.inner(), 1.0, 1.0, 0.0), Said::Nothing);
    }

    /// A masked field shows what was typed while its control is held, and not after.
    #[test]
    fn a_masked_field_is_shown_while_its_control_is_held() {
        let mut form = one(Field::masked("Passphrase", FIELD_MAX), "wéi");
        assert!(form.html().contains(">\u{2022}\u{2022}\u{2022}<"));
        let doc = laid_out(&form);
        let (x, y, w, h) = rect(&doc.inner(), &format!("{SHOW_ID}0"));
        let before = form.revision();
        assert_eq!(
            form.press(&doc.inner(), x + w / 2.0, y + h / 2.0, 0.0),
            Said::Nothing
        );
        assert!(form.html().contains(">wéi<"));
        assert_ne!(form.revision(), before, "it is drawn again");
        assert!(form.released());
        assert!(!form.html().contains("wéi"));
        assert!(!form.released(), "nothing was shown");
    }

    /// What was typed is in no `Debug`, and the type that holds it is zeroed when dropped.
    #[test]
    fn what_was_typed_is_not_printed_and_is_zeroed_on_drop() {
        fn zeroed_on_drop<T: zeroize::ZeroizeOnDrop>(_: &T) {}
        let form = one(Field::masked("Passphrase", FIELD_MAX), "correct horse");
        let held = form.field(0).unwrap().value();
        zeroed_on_drop(&held.0);
        for printed in [
            format!("{held:?}"),
            format!("{held:#?}"),
            format!("{:?}", text("correct horse")),
            format!("{:?}", PromptKey::Composing(held.clone(), Some(3))),
        ] {
            assert!(!printed.contains("correct"), "Debug prints what was typed");
        }
        assert!(!form.html().contains("correct"), "the mask is off");
        assert_eq!(held.secret().expose(), "correct horse");
        assert_eq!(format!("{:?}", held.secret()), "<redacted>");
    }

    /// The card at [`SIZE`], as pixels from the CPU renderer.
    fn pixels(form: &Form) -> Vec<u8> {
        crate::through_blitz::render_at(&card(form), SIZE.0, SIZE.1)
    }

    /// The pixels in columns `x0..x1` and rows `y0..y1` that differ from the ground, as one flag
    /// each, row by row. The ground is the same row in column `ground`.
    fn ink(buf: &[u8], ground: u32, (x0, x1): (f32, f32), (y0, y1): (f32, f32)) -> Vec<bool> {
        let at = |x: u32, y: u32| {
            let i = ((y * SIZE.0 + x) * 4) as usize;
            &buf[i..i + 3]
        };
        (y0 as u32..y1 as u32)
            .flat_map(|y| (x0.round() as u32..x1.round() as u32).map(move |x| (x, y)))
            .map(|(x, y)| {
                let ground = at(ground, y);
                at(x, y)
                    .iter()
                    .zip(ground)
                    .any(|(a, b)| a.abs_diff(*b) > 48)
            })
            .collect()
    }

    /// **A masked field draws dots and a plain one its text, each with its caret**, in pixels.
    ///
    /// The dots say how many characters there are and nothing of which: two values of one
    /// length are the same picture, and the plain field's two are not. The caret is a filled
    /// column where the document puts it, and is gone when the focus is.
    #[test]
    fn a_masked_field_draws_dots_and_a_plain_one_its_text_with_the_caret() {
        let masked = |t: &str| one(Field::masked("Passphrase", FIELD_MAX), t);
        let plain = |t: &str| one(name(FIELD_MAX), t);
        assert!(pixels(&masked("Wl8")) == pixels(&masked("gMi")));
        assert!(pixels(&plain("Wl8")) != pixels(&plain("gMi")));

        for (mut form, dots) in [(masked("WWW"), true), (plain("WWW"), false)] {
            let doc = laid_out(&form);
            let (x, y, _, h) = rect(&doc.inner(), &format!("{LINE_ID}0"));
            let (cx, cy, cw, ch) = form.caret(&doc.inner()).unwrap();
            let buf = pixels(&form);
            let line = (y, y + h);
            let ground = x as u32 - 6; // Inside the well, left of its line.
            let step = (cx as f32 - x) / 3.0;
            let count = |ink: &[bool]| ink.iter().filter(|on| **on).count();
            for n in 0..3u8 {
                let left = x + f32::from(n) * step;
                let drawn = ink(&buf, ground, (left, left + step), line);
                let rows = drawn
                    .chunks(drawn.len() / (line.1 as usize - line.0 as usize))
                    .filter(|row| row.contains(&true))
                    .count();
                assert!(count(&drawn) > 4, "character {n} is not drawn");
                // A dot is a few rows tall; a capital is most of the line's height.
                assert_eq!(rows < 8, dots, "character {n} is {rows} rows tall");
            }
            let caret = |buf: &[u8]| {
                let (cx, cy) = (cx as f32, cy as f32);
                let column = (cx, cx + cw as f32);
                count(&ink(buf, ground, column, (cy + 1.0, cy + ch as f32 - 1.0)))
            };
            assert!(caret(&buf) as f64 >= ch - 4.0, "{} of {ch}", caret(&buf));
            form.key(&PromptKey::Tab { back: false });
            // The last capital's edge can reach into the caret's column, by a few rows.
            let left = caret(&pixels(&form)) as f64;
            assert!(left < ch / 2.0, "no focus, and {left} rows of a caret");
        }
    }

    /// The most a field takes is drawn whole, in lines that stay inside the well.
    #[test]
    fn a_long_value_wraps_inside_its_well() {
        let form = one(name(FIELD_MAX), &"W".repeat(FIELD_MAX));
        assert_eq!(value(&form, 0).len(), FIELD_MAX);
        let doc = laid_out(&form);
        let (x, y, w, h) = rect(&doc.inner(), &format!("{FIELD_ID}0"));
        let (cx, cy, _, ch) = form.caret(&doc.inner()).unwrap();
        let (_, _, _, empty) = rect(&laid_out(&two()).inner(), &format!("{FIELD_ID}0"));
        assert!(h > 3.0 * empty, "{h} {empty}");
        assert!(cx as f32 > x && (cx as f32) < x + w, "{cx} in {x} {w}");
        assert!(
            cy as f32 > y && (cy + ch) as f32 <= y + h,
            "{cy} in {y} {h}"
        );
    }
}
