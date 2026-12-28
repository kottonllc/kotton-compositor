// SPDX-License-Identifier: AGPL-3.0-or-later
//! What a person types into the compositor's own questions: one field, and the form that holds
//! a prompt's fields and its buttons.
//!
//! Nothing here knows a window. A key, a press and composed text arrive as values, and what is
//! drawn leaves as markup, so every rule is tested without one.
//!
//! A *character* is what a person sees as one: an extended grapheme cluster.

use blitz_dom::BaseDocument;
use kotton_wire::ipc::SecretText;
use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroizing;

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
.show { margin-left: auto; padding-left: var(--space-3); font-family: var(--font-ui);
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
/// The id of the caret, which is in the document only while a field has the focus.
const CARET_ID: &str = "prompt-caret";
/// A field's well is this and its number.
const FIELD_ID: &str = "prompt-field-";
/// The line of text in a field's well is this and its number.
const LINE_ID: &str = "prompt-line-";
/// A masked field's control to show what was typed is this and its number.
const SHOW_ID: &str = "prompt-show-";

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
fn printable(text: &str) -> Held {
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

/// Text being composed at a field's caret. It is drawn and is not part of the value.
struct Composing {
    text: Held,
    /// Where the input method shows its caret; `None` hides it.
    caret: Option<usize>,
}

/// **One line of text a person types.** The caret moves by whole characters; the whole of
/// the text is selected or none of it is, and nothing is copied out.
pub(crate) struct Field {
    label: String,
    hint: String,
    masked: bool,
    max: usize,
    value: Held,
    /// A byte offset into the value, always between two characters.
    caret: usize,
    /// All of the value is selected: what is typed next goes in its place. Never with an empty
    /// value, nor while text is being composed. The caret is at the end, and is not drawn.
    selected: bool,
    composing: Option<Composing>,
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
            selected: false,
            composing: None,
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

    fn remove(&mut self, from: usize, to: usize) {
        self.value.0.replace_range(from..to, "");
        self.caret = self.stop_from(from);
    }

    fn select_all(&mut self) {
        if self.composing.is_none() {
            self.caret = self.value.as_str().len();
            self.selected = self.caret > 0;
        }
    }

    /// Take out what is selected, if anything is.
    fn remove_selected(&mut self) {
        if std::mem::take(&mut self.selected) {
            self.remove(0, self.value.as_str().len());
        }
    }

    /// Put `text` at the caret, or in place of what is selected, without its line breaks and
    /// control characters. Nothing at all goes in, and what is selected stays, when the whole of
    /// it does not fit: half a pasted passphrase would look like one.
    fn insert(&mut self, text: &str) {
        self.composing = None;
        let text = printable(text);
        if self.selected {
            let fits = text.as_str().len() <= self.max * BYTES_PER_CHAR
                && text.as_str().graphemes(true).count() <= self.max;
            if text.as_str().is_empty() || !fits {
                return;
            }
            self.remove_selected();
        }
        let (at, len) = (self.caret, text.as_str().len());
        if self.value.as_str().len() + len > self.max * BYTES_PER_CHAR {
            return;
        }
        self.value.0.insert_str(at, text.as_str());
        if self.value.as_str().graphemes(true).count() > self.max {
            self.value.0.replace_range(at..at + len, "");
            return;
        }
        self.caret = self.stop_from(at + len);
    }

    fn compose(&mut self, text: &str, caret: Option<usize>) {
        let kept = printable(text);
        if !kept.as_str().is_empty() {
            self.remove_selected();
        }
        self.composing = (!kept.as_str().is_empty()).then(|| Composing {
            // The input method counts the characters that were dropped; the drawing does not.
            caret: caret.map(|at| {
                text.get(..at)
                    .map_or(kept.as_str().len(), |head| printable(head).as_str().len())
            }),
            text: kept,
        });
    }

    /// With all of it selected, Left and Right go to its start and its end, and Backspace and
    /// Delete empty it.
    fn key(&mut self, key: &PromptKey) {
        match key {
            PromptKey::Text(text) => return self.insert(text.as_str()),
            PromptKey::Composing(text, caret) => return self.compose(text.as_str(), *caret),
            PromptKey::SelectAll => return self.select_all(),
            PromptKey::Backspace | PromptKey::Delete if self.selected => self.remove_selected(),
            PromptKey::Left if self.selected => self.caret = 0,
            PromptKey::Backspace => self.remove(self.before(self.caret), self.caret),
            PromptKey::Delete => self.remove(self.caret, self.after(self.caret)),
            PromptKey::Left => self.caret = self.before(self.caret),
            PromptKey::Right => self.caret = self.after(self.caret),
            PromptKey::Home => self.caret = 0,
            PromptKey::End => self.caret = self.value.as_str().len(),
            _ => return,
        }
        self.selected = false;
    }

    /// Put the caret at `drawn`, a byte offset into the line as it is drawn with the value
    /// hidden or not as `shown` says. While text is being composed the caret stays where the
    /// input method has it.
    fn click(&mut self, drawn: usize, shown: bool) {
        if self.composing.is_some() {
            return;
        }
        self.selected = false;
        self.caret = if self.masked && !shown {
            self.stops().nth(drawn / DOT.len())
        } else {
            self.stops().rev().find(|s| *s <= drawn)
        }
        .unwrap_or(self.value.as_str().len());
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
    /// the caret, which is there and not drawn while the text is selected.
    fn html(&self, number: usize, focused: bool, shown: bool) -> String {
        let value = self.value.as_str();
        let (head, tail) = value.split_at_checked(self.caret).unwrap_or((value, ""));
        let typed = |text: &str| {
            let face = self.face(text, shown);
            if face.is_empty() {
                face
            } else {
                let selected = if self.selected { " selected" } else { "" };
                format!("<span class=\"typed{selected}\">{face}</span>")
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
            None if focused => caret(self.selected),
            None => String::new(),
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
        let show = if self.masked {
            format!("<div class=\"show\" id=\"{SHOW_ID}{number}\" role=\"button\">Show</div>")
        } else {
            String::new()
        };
        format!(
            "<div class=\"field\"><p class=\"label\">{label}</p>\
             <div class=\"well{on}\" id=\"{FIELD_ID}{number}\">\
             <div class=\"line\" id=\"{LINE_ID}{number}\">{head}{at_caret}{tail}{hint}</div>\
             {show}</div></div>",
            on = if focused { " on" } else { "" },
            label = crate::escaped(&self.label),
            head = typed(head),
            tail = typed(tail),
        )
    }
}

/// What has the focus: a field by its number, or one of the buttons after them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Focus {
    /// Nothing, until Tab: where a prompt with no field starts.
    Nowhere,
    Field(usize),
    Decline,
    Act,
}

/// What a key or a press asked of the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    Nothing,
    /// The button that declines.
    Decline,
    /// Escape.
    Escape,
    /// Answer with what the fields hold. Whether they hold an answer is the prompt's to say.
    Act,
}

/// **The fields of one prompt, in order, and its buttons.** It holds which of them has the
/// focus, and whether a masked field is being shown.
pub(crate) struct Form {
    fields: Vec<Field>,
    focus: Focus,
    /// Whether there is a button that declines beside the one that acts.
    declines: bool,
    /// The masked field whose control is held down.
    shown: Option<usize>,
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
            declines: true,
            shown: None,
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

    /// The field that has the focus: its number, and whether it is masked.
    pub(crate) fn focused(&self) -> Option<(usize, bool)> {
        match self.focus {
            Focus::Field(n) => self.fields.get(n).map(|f| (n, f.masked)),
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
                field.selected = false;
            }
            self.focus = focus;
        }
    }

    fn step(&self, back: bool) -> Focus {
        let order: Vec<Focus> = (0..self.fields.len())
            .map(Focus::Field)
            .chain(self.declines.then_some(Focus::Decline))
            .chain([Focus::Act])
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
        let pressed = match key {
            PromptKey::Enter => true,
            PromptKey::Text(text) => text.as_str() == " ",
            _ => false,
        };
        match (key, self.focus) {
            (PromptKey::Escape, _) => return Said::Escape,
            (PromptKey::Tab { back }, _) => self.set_focus(self.step(*back)),
            (_, Focus::Decline) if pressed => return Said::Decline,
            (_, Focus::Act) if pressed => return Said::Act,
            (PromptKey::Enter, Focus::Field(n)) if n + 1 == self.fields.len() => return Said::Act,
            (PromptKey::Enter, Focus::Field(_)) => self.set_focus(self.step(false)),
            _ => {
                if let Some(field) = self.focused_mut() {
                    field.key(key);
                }
            }
        }
        Said::Nothing
    }

    /// Put the clipboard's text at the focused field's caret, or in place of what is selected.
    pub(crate) fn paste(&mut self, text: &str) {
        self.revision += 1;
        if let Some(field) = self.focused_mut() {
            field.insert(text);
        }
    }

    /// **A press at `(x, y)`** in `doc`, which was built from [`Self::html`]. A button is
    /// pressed; a field takes the focus with its caret at the press; a masked field's control
    /// shows what was typed until [`Self::released`].
    pub(crate) fn press(&mut self, doc: &BaseDocument, x: f32, y: f32) -> Said {
        let mut at = doc.hit(x, y).map(|hit| hit.node_id);
        while let Some(node) = at.and_then(|id| doc.get_node(id)) {
            let id = node
                .attrs()
                .and_then(|attrs| attrs.iter().find(|a| a.name.local.as_ref() == "id"))
                .map_or("", |a| a.value.as_ref());
            let number = |prefix: &str| {
                id.strip_prefix(prefix)
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|n| *n < self.fields.len())
            };
            if id == PROMPT_DECLINE_ID {
                return Said::Decline;
            } else if id == PROMPT_ACT_ID {
                return Said::Act;
            } else if let Some(n) = number(SHOW_ID) {
                self.revision += 1;
                self.set_focus(Focus::Field(n));
                self.shown = Some(n);
                return Said::Nothing;
            } else if let Some(n) = number(FIELD_ID) {
                let drawn = offset_at(doc, n, x, y);
                self.revision += 1;
                self.set_focus(Focus::Field(n));
                let shown = self.shown == Some(n);
                self.fields[n].click(drawn, shown);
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
        self.fields
            .iter()
            .enumerate()
            .map(|(n, field)| field.html(n, self.focus == Focus::Field(n), self.shown == Some(n)))
            .collect()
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
    doc.query_selector(&format!("#{LINE_ID}{n}"))
        .ok()
        .flatten()
        .and_then(|id| doc.get_node(id))
        .and_then(|line| {
            let at = line.absolute_position(0.0, 0.0);
            line.text_offset_at_point(x - at.x, y - at.y)
        })
        .unwrap_or(0)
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
            assert!(!form.fields[0].selected, "there is nothing to select");
            // Text being composed is the input method's.
            keys(
                &mut form,
                &[text("a"), Composing("b".into(), None), SelectAll],
            );
            assert!(!selected(&form));
        }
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
                assert_eq!(form.press(&inner, press, mid), Said::Nothing);
                assert_eq!(form.focus(), Focus::Field(n));
                assert_eq!(form.fields[n].caret, at, "field {n}, a press at {press}");
            }
            form.press(&inner, x + 20.0 * step, mid);
            assert_eq!(form.fields[n].caret, 6);
        }
        // An empty field's hint is not text to stand in.
        let mut empty = two();
        let doc = laid_out(&empty);
        let (x, y, _, h) = rect(&doc.inner(), &format!("{LINE_ID}0"));
        empty.press(&doc.inner(), x + 2.8 * step, y + h / 2.0);
        assert_eq!(empty.fields[0].caret, 0);
        // The two buttons, and the ground.
        for (id, said) in [
            (PROMPT_DECLINE_ID, Said::Decline),
            (PROMPT_ACT_ID, Said::Act),
        ] {
            let (x, y, w, h) = rect(&doc.inner(), id);
            assert_eq!(empty.press(&doc.inner(), x + w / 2.0, y + h / 2.0), said);
        }
        assert_eq!(empty.press(&doc.inner(), 1.0, 1.0), Said::Nothing);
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
            form.press(&doc.inner(), x + w / 2.0, y + h / 2.0),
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
