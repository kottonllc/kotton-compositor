// SPDX-License-Identifier: AGPL-3.0-or-later
//! **Two of the cards about a drive**: the one a drive is made on, and the one that shows a drive only
//! this computer has and renames it. The two about a drive a host keeps are `hosted.rs`'s.
//!
//! Each is held as every other card is, by [`crate::pick::Note`], which says when it has settled,
//! draws it and gives it the input. This module is what is on them and what the person did there.
//! What was typed goes to the daemon and nowhere else: nothing here logs, and `scripts/hygiene.sh`
//! holds that.

use blitz_dom::BaseDocument;
use kotton_wire::kuid_ipc::{
    CopiesAsked, DriveCard, DriveCardAnswer, DriveKeeper, DriveNameRefusal,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::field::{Field, Focus, Form, Held, PromptKey, Said, FIELD_MAX, FIELD_STYLE};
use crate::pick::{drawn_name, extension, is_on, page, CARD_STYLE};
use crate::settings::SETTINGS_STYLE;
use crate::{escaped, Contrast, Theme, TOKENS_CSS};

/// What one copy means, as the copies row says it once it is opened.
const ONE_COPY: &str = "Everything in this drive is on this computer and nowhere else. If this \
                        computer is lost or breaks, these files are gone.";

/// What the list of who can keep a new drive is headed.
const WHICH_KEEPS_IT: &str = "Which computer keeps it";

/// What is said of a title that was emptied.
const NEEDS_A_NAME: &str = "A drive needs a name.";

/// The field, and on the settings card the title it is drawn in. The form's two buttons are Cancel
/// and Make drive on one card, after the keepers where it lists them, and on the other the copies row
/// and Done: that is the order Tab goes in.
const NAME: Focus = Focus::Field(0);

/// What of a card a point is on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Cancel, or Done.
    Close,
    Make,
    /// Who can keep a new drive, by its place in the list.
    Keeper(usize),
    Copies,
    /// The name, while it is not a field.
    Title,
    Field,
    /// The card, and nothing on it.
    Card,
}

/// A card about a drive, and what has been typed on it.
pub(crate) struct Drive {
    /// As the daemon said it last.
    card: DriveCard,
    form: Form,
    /// Who is to keep the new drive, once the person has said.
    chosen: Option<DriveKeeper>,
    /// Whether the settings card's title is a field.
    renaming: bool,
    /// The key that made the title a field may still be down. What it repeats is not typed.
    opening: bool,
    /// Whether the copies row is open.
    open: bool,
    /// The name the daemon was sent and has not answered yet.
    sent: Option<Held>,
    /// How many names were sent and then left, whose answers are still to come and are for nothing
    /// that is on the card now. The daemon answers names in their order.
    left: u32,
    /// Why the last name was refused, in words.
    refused: Option<String>,
    /// Done was chosen with a name on its way: the card closes when the daemon has taken it, and
    /// takes nothing but Escape until then.
    closing: bool,
    /// What the left button went down on, while it is down.
    pressed: Option<Part>,
    /// What the person did, until it is told.
    said: Option<DriveCardAnswer>,
    changes: u64,
}

impl Drive {
    pub(crate) fn new(card: DriveCard) -> Self {
        let mut form = Form::new(vec![Field::plain("Name", "", FIELD_MAX)]);
        if matches!(card, DriveCard::OneComputer { .. }) {
            form.focus_on(Focus::Nowhere);
        }
        form.set_choices(keepers_of(&card).len());
        let mut drive = Self {
            card: card.clone(),
            form,
            chosen: None,
            renaming: false,
            opening: false,
            open: false,
            sent: None,
            left: 0,
            refused: None,
            closing: false,
            pressed: None,
            said: None,
            changes: 0,
        };
        drive.refused = refusal_of(&card).map(|why| drive.words(why));
        drive
    }

    /// Another number whenever it may be drawn differently.
    pub(crate) fn revision(&self) -> u64 {
        self.changes + self.form.revision()
    }

    /// What the person did since this was asked last.
    pub(crate) fn said(&mut self) -> Option<DriveCardAnswer> {
        self.said.take()
    }

    /// The drive's name, on the card of a drive there is.
    fn name(&self) -> Option<&str> {
        match &self.card {
            DriveCard::OneComputer { name, .. } => Some(name.expose()),
            _ => None,
        }
    }

    /// Whether there is a field on it.
    fn has_field(&self) -> bool {
        self.renaming || self.name().is_none()
    }

    /// Whether what is typed goes into the field.
    pub(crate) fn takes_text(&self) -> bool {
        self.has_field() && !self.closing && self.form.focus() == NAME
    }

    fn typed(&self) -> &Held {
        self.form.field(0).expect("a card has one field").value()
    }

    /// Where the caret is drawn in `doc`, while what is typed goes into the field.
    pub(crate) fn caret(&self, doc: &BaseDocument) -> Option<(f64, f64, f64, f64)> {
        self.form.caret(doc).filter(|_| self.takes_text())
    }

    /// Something is over the card: a press is let go of, and text being composed is dropped.
    pub(crate) fn covered(&mut self) {
        self.pressed = None;
        self.form.cancel_composing();
    }

    /// **The daemon says what is on the card from now.** What is typed stays. Every field of the
    /// card comes each time, so one that changes the space and nothing else is the drive measured,
    /// and no answer to a name. It sends no name, whatever is in the field: only the person's own act
    /// on the card does.
    pub(crate) fn now(&mut self, card: DriveCard) {
        self.changes += 1;
        let answers = match (&self.card, &card) {
            (
                DriveCard::OneComputer {
                    name,
                    space_used,
                    refused,
                },
                DriveCard::OneComputer {
                    name: new_name,
                    space_used: new_space,
                    refused: new_refused,
                },
            ) => space_used == new_space || (name, refused) != (new_name, new_refused),
            (DriveCard::New { .. }, DriveCard::New { .. }) => true,
            // A card does not become the other one.
            _ => return,
        };
        self.card = card;
        let keepers = keepers_of(&self.card);
        self.form.set_choices(keepers.len());
        self.chosen = self.chosen.filter(|chosen| keepers.contains(chosen));
        if !answers {
            return;
        }
        if self.left > 0 {
            self.left -= 1;
            return;
        }
        let Some(why) = refusal_of(&self.card) else {
            let sent = self.sent.take();
            self.refused = None;
            if sent.is_some_and(|sent| sent == *self.typed()) {
                self.renaming = false;
            }
            if std::mem::take(&mut self.closing) {
                self.said = Some(DriveCardAnswer::Closed);
            }
            return;
        };
        // Escape may have taken the field away since the name was sent.
        self.refused = self.has_field().then(|| self.words(why));
        self.sent = None;
        self.closing = false;
        if self.has_field() {
            self.form.focus_on(NAME);
        }
    }

    /// Why a name was refused, in words. The name is the one that was sent, with its spaces as the
    /// daemon reads them.
    fn words(&self, why: DriveNameRefusal) -> String {
        match why {
            DriveNameRefusal::Taken => {
                let name = self.sent.as_ref().unwrap_or(self.typed()).as_str();
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                let name = drawn_name(&name, CopiesAsked::NAME_CHARS);
                format!("You already have a drive called “{name}”.")
            }
            DriveNameRefusal::TooLong => "That name is too long.".to_owned(),
            DriveNameRefusal::NotUsable => "That name can't be used.".to_owned(),
            DriveNameRefusal::Failed if self.name().is_none() => {
                "The drive could not be made.".to_owned()
            }
            DriveNameRefusal::Failed => "The name could not be changed.".to_owned(),
        }
    }

    /// The form, for what a person types in it. A refusal is of the name that was there, and goes
    /// when the name changes.
    fn typing<T>(&mut self, types: impl FnOnce(&mut Form) -> T) -> T {
        let was = self.typed().clone();
        let said = types(&mut self.form);
        if was != *self.typed() {
            self.refused = None;
        }
        said
    }

    /// Whether the title is a field with no name in it.
    fn is_emptied(&self) -> bool {
        self.renaming && self.typed().as_str().trim().is_empty()
    }

    /// Say that a drive needs a name, and keep the field for one.
    fn ask_for_a_name(&mut self) {
        self.forget_what_was_sent();
        self.refused = Some(NEEDS_A_NAME.to_owned());
        self.form.focus_on(NAME);
    }

    /// Whether the field holds a name to send: one is there, and it is not the drive's already.
    fn has_new_name(&self) -> bool {
        let typed = self.typed().as_str().trim();
        !typed.is_empty() && self.name().map(str::trim) != Some(typed)
    }

    /// Whether the card lists who can keep the drive and nobody is chosen.
    fn needs_a_keeper(&self) -> bool {
        self.chosen.is_none() && !keepers_of(&self.card).is_empty()
    }

    /// Choose who keeps the drive. It stays as it was sent while a name is on its way.
    fn choose(&mut self, n: usize) {
        if self.sent.is_none() {
            self.chosen = keepers_of(&self.card).get(n).copied();
        }
    }

    /// Send what is typed, and who is chosen where the card lists them, unless a name is on its way.
    fn send(&mut self) {
        if self.sent.is_none() {
            self.sent = Some(self.typed().clone());
            let name = self.typed().secret();
            self.said = Some(match self.chosen {
                Some(keeper) => DriveCardAnswer::NamedFor { name, keeper },
                None => DriveCardAnswer::Named(name),
            });
        }
    }

    /// Enter in the field, or Make drive. A new drive with no name is not made, and one with nobody
    /// chosen to keep it goes on to the list of them. A title that was emptied asks for a name, and
    /// one left as it was is the name there was.
    fn send_name(&mut self) {
        self.form.cancel_composing();
        if self.has_new_name() && self.needs_a_keeper() {
            self.form.focus_on(Focus::Choice(0));
        } else if self.has_new_name() {
            self.send();
        } else if self.is_emptied() {
            self.ask_for_a_name();
        } else if self.renaming {
            self.leave_the_name();
        }
    }

    fn rename(&mut self) {
        let name = self.name().unwrap_or_default();
        let field = Field::plain("Name", "", FIELD_MAX).holding(name);
        self.form = Form::new(vec![field]);
        // The new form counts its changes from none.
        self.changes += 1 << 32;
        (self.renaming, self.refused) = (true, None);
    }

    /// A name on its way is not waited for any more.
    fn forget_what_was_sent(&mut self) {
        self.left += u32::from(self.sent.take().is_some());
    }

    fn leave_the_name(&mut self) {
        self.forget_what_was_sent();
        (self.renaming, self.refused, self.closing) = (false, None, false);
    }

    /// Done. A name in the title is sent first, and the card closes once it is taken. It stays for a
    /// title that was emptied.
    fn done(&mut self) {
        if self.renaming && self.has_new_name() {
            // One that was changed since Enter is another name.
            if self.sent.as_ref().is_some_and(|sent| sent != self.typed()) {
                self.forget_what_was_sent();
            }
            self.send();
            self.closing = true;
            self.form.focus_on(Focus::Nowhere);
        } else if self.is_emptied() {
            self.ask_for_a_name();
        } else {
            self.said = Some(DriveCardAnswer::Closed);
        }
    }

    /// Cancel, or Done.
    fn close(&mut self) {
        self.form.cancel_composing();
        match self.name() {
            Some(_) => self.done(),
            None => self.said = Some(DriveCardAnswer::Closed),
        }
    }

    /// Whether Cancel or Done sends no name, and so waits for nothing.
    fn sends_nothing(&self) -> bool {
        !(self.renaming && self.has_new_name())
    }

    /// **A key, or text from an input method.** Typing goes into the field at once. What acts does
    /// once the card has `settled` and not while the key is held down; Escape, Cancel and Done need
    /// not wait.
    pub(crate) fn key(&mut self, key: &PromptKey, repeat: bool, settled: bool) {
        self.changes += 1;
        let presses = matches!(key, PromptKey::Enter)
            || matches!(key, PromptKey::Text(text) if text.as_str() == " ");
        if matches!(key, PromptKey::Escape) {
            self.form.cancel_composing();
            match (repeat, self.renaming) {
                (true, _) => {}
                (false, true) => self.leave_the_name(),
                (false, false) => self.said = Some(DriveCardAnswer::Closed),
            }
            return;
        }
        // An input method that begins says that nothing is composed, and no key is let go of by it.
        if !repeat && !matches!(key, PromptKey::Composing(..)) {
            self.opening = false;
        }
        if self.closing || (repeat && self.opening) {
            return;
        }
        if !self.has_field() && self.form.focus() == NAME && !matches!(key, PromptKey::Tab { .. }) {
            if presses && settled && !repeat {
                self.rename();
                self.opening = true;
            }
            return;
        }
        let on = self.form.focus();
        let said = self.typing(|form| form.key(key));
        if repeat {
            return;
        }
        match (said, on) {
            (Said::Act, NAME) if settled => self.send_name(),
            (Said::Act, Focus::Act) if self.name().is_some() => {
                if settled || self.sends_nothing() {
                    self.close();
                }
            }
            (Said::Act, Focus::Act) if settled => self.send_name(),
            (Said::Choice(n), _) if settled => self.choose(n),
            (Said::Decline, _) if self.name().is_none() => self.close(),
            (Said::Decline, _) if settled => self.open = !self.open,
            _ => {}
        }
    }

    /// Put the clipboard's text in the field.
    pub(crate) fn paste(&mut self, text: &str) {
        if self.takes_text() {
            self.typing(|form| form.paste(text));
        }
    }

    fn part_at(&self, doc: &BaseDocument, at: (f32, f32)) -> Option<Part> {
        let mut keepers = 0..keepers_of(&self.card).len();
        if let Some(n) = keepers.find(|n| is_on(doc, &format!("#keeper-{n}"), at)) {
            return Some(Part::Keeper(n));
        }
        [
            (".close", Part::Close),
            (".choose", Part::Make),
            (".copies", Part::Copies),
            (".title", Part::Title),
            (".well", Part::Field),
            ("[role=dialog]", Part::Card),
        ]
        .into_iter()
        .find_map(|(selector, part)| is_on(doc, selector, at).then_some(part))
    }

    /// **The left button goes down.** In the field it puts the caret there, or
    /// selects the word there where it is the second of a double click.
    pub(crate) fn press(&mut self, doc: &BaseDocument, at: (f32, f32), now: f64, settled: bool) {
        if self.closing {
            return;
        }
        let part = self.part_at(doc, at);
        if part == Some(Part::Field) {
            self.form.press(doc, at.0, at.1, now);
        }
        let waits = part != Some(Part::Close) || !self.sends_nothing();
        self.pressed = part.filter(|_| settled || !waits);
    }

    /// The left button comes up: it does something only where the press was on the same.
    pub(crate) fn release_at(&mut self, doc: &BaseDocument, at: (f32, f32)) {
        let Some(part) = self.pressed.take() else {
            return;
        };
        if self.part_at(doc, at) != Some(part) {
            return;
        }
        self.changes += 1;
        if self.name().is_some() && matches!(part, Part::Copies | Part::Card) {
            self.form.focus_on(Focus::Nowhere);
            // Anywhere else on the card is where a name in the title is sent from.
            if self.renaming {
                self.send_name();
            }
        }
        match part {
            Part::Close => self.close(),
            Part::Make => self.send_name(),
            Part::Keeper(n) => {
                self.choose(n);
                // What is typed next is the name.
                self.form.focus_on(NAME);
            }
            Part::Copies => self.open = !self.open,
            Part::Title => self.rename(),
            Part::Field | Part::Card => {}
        }
    }

    /// Lay out `doc`, which was built from [`Self::html`].
    pub(crate) fn lay_out(&self, doc: &mut BaseDocument, now: f64) {
        Self::fit_title(self.name(), doc, now);
    }

    /// Lay out `doc` with as much of the name in the title as there is room for: all of it, or its
    /// start, "…" and its extension.
    pub(crate) fn fit_title(name: Option<&str>, doc: &mut BaseDocument, now: f64) {
        let find = |selector| doc.query_selector(selector).ok().flatten();
        let (title, span) = (find(".title"), find(".title span"));
        let words = span.and_then(|span| doc.get_node(span)?.children.first());
        let last = find(".title .pencil").or(span);
        let (Some(name), Some(title), Some(last), Some(&words)) = (name, title, last, words) else {
            doc.resolve(now);
            return;
        };
        let mut fits = |name: &str| {
            doc.mutate().set_node_text(words, name);
            doc.resolve(now);
            let layout = |id| doc.get_node(id).map(|node| *node.final_layout());
            layout(title)
                .zip(layout(last))
                .is_none_or(|(title, last)| last.location.x + last.size.width <= title.size.width)
        };
        let name = drawn_name(name, CopiesAsked::NAME_CHARS);
        if fits(&name) {
            return;
        }
        // An extension there is no room for beside one letter is cut like the rest.
        for (start, end) in [extension(&name), (name.as_str(), "")] {
            let letters = start.grapheme_indices(true);
            let ends: Vec<usize> = letters.map(|(at, letter)| at + letter.len()).collect();
            let cut = |at: usize| format!("{}…{end}", &start[..at]);
            let fit = ends.partition_point(|at| fits(&cut(*at)));
            if let Some(last) = fit.checked_sub(1) {
                fits(&cut(ends[last]));
                return;
            }
        }
    }

    /// One of the choices a card lists, by its number: what it is and what more is said of it, whether
    /// it is chosen, and whether the keyboard is on it.
    pub(crate) fn choice(n: usize, what: &str, more: &str, chosen: bool, at: bool) -> String {
        format!(
            "<div class=\"keeper{on}{ring}\" id=\"keeper-{n}\" role=\"radio\" \
             aria-checked=\"{chosen}\"><div class=\"mark\"></div>\
             <div><div>{what}</div>{more}</div></div>",
            on = if chosen { " chosen" } else { "" },
            ring = if at { " at" } else { "" },
        )
    }

    /// Who can keep a new drive, as the card lists them: nothing where the daemon named nobody.
    fn keepers(&self) -> String {
        let keepers = keepers_of(&self.card);
        if keepers.is_empty() {
            return String::new();
        }
        let rows = keepers.iter().enumerate().map(|(n, keeper)| {
            let chosen = self.chosen == Some(*keeper);
            let (who, more) = match keeper {
                DriveKeeper::ThisComputer => (
                    "This computer\u{2019}s host",
                    "<div class=\"more\">The only full copy is on this computer.</div>",
                ),
                DriveKeeper::OnlyThisComputer => ("Only this computer", ""),
            };
            Self::choice(n, who, more, chosen, self.form.focus() == Focus::Choice(n))
        });
        format!(
            "<div class=\"keepers\" role=\"radiogroup\" aria-label=\"{WHICH_KEEPS_IT}\">\
             <div class=\"label\">{WHICH_KEEPS_IT}</div>{}</div>",
            rows.collect::<String>()
        )
    }

    pub(crate) fn html(&self, theme: Theme, contrast: Contrast) -> String {
        let refused = self.refused.as_ref().map_or(String::new(), |why| {
            format!(
                "<div class=\"refused\" role=\"alert\">{}</div>",
                escaped(why)
            )
        });
        let ring = |focus, class| {
            let there = self.form.focus() == focus;
            if there {
                class
            } else {
                ""
            }
        };
        let DriveCard::OneComputer {
            name, space_used, ..
        } = &self.card
        else {
            let shut = !self.has_new_name() || self.needs_a_keeper();
            let body = format!(
                "<div class=\"note lifted{cancel}{choose}\" role=\"dialog\" aria-label=\"New drive\">\
                 <div class=\"heading\">New drive</div>{field}{refused}{keepers}\
                 <div class=\"acts\">\
                 <div class=\"act cancel close\" role=\"button\">Cancel</div>\
                 <div class=\"act choose{shut}\" role=\"button\" aria-disabled=\"{off}\">Make drive</div>\
                 </div></div>",
                cancel = ring(Focus::Decline, " on-cancel"),
                choose = ring(Focus::Act, " on-choose"),
                field = self.form.html(),
                keepers = self.keepers(),
                shut = if shut { " shut" } else { "" },
                off = shut,
            );
            return page(
                theme,
                contrast,
                &[CARD_STYLE, NAME_STYLE, FIELD_STYLE],
                &body,
            );
        };
        let shown = escaped(&drawn_name(name.expose(), CopiesAsked::NAME_CHARS));
        let title = if self.renaming {
            format!("<div class=\"naming\">{}</div>", self.form.html())
        } else {
            format!(
                "<div class=\"title{ring}\" role=\"button\"><span>{shown}</span>{pencil}</div>",
                ring = ring(NAME, " ring"),
                pencil = pencil(theme, contrast),
            )
        };
        let (open, more) = if self.open {
            (" open", format!("<div class=\"more\">{ONE_COPY}</div>"))
        } else {
            ("", String::new())
        };
        let body = format!(
            "<div class=\"settings\" role=\"dialog\" aria-label=\"{shown}\">\
             <div class=\"top\">{title}\
             <div class=\"done close{done}\" role=\"button\">Done</div></div>{refused}\
             <div class=\"box\">\
             <div class=\"row copies{open}\" role=\"button\" aria-expanded=\"{is_open}\">\
             <div class=\"line-of{copies}\"><div class=\"what\">1 copy, on this computer</div>\
             <div class=\"chevron\"></div></div>{more}</div>\
             <div class=\"row\"><div class=\"line-of\">\
             <div class=\"what\">Files and Trash</div>\
             <div class=\"value space\">{space}</div></div></div>\
             </div></div>",
            done = ring(Focus::Act, " ring"),
            copies = ring(Focus::Decline, " ring"),
            is_open = self.open,
            space = space_used.map_or(String::new(), size),
        );
        page(
            theme,
            contrast,
            &[CARD_STYLE, SETTINGS_STYLE, NAME_STYLE, FIELD_STYLE],
            &body,
        )
    }
}

fn refusal_of(card: &DriveCard) -> Option<DriveNameRefusal> {
    match card {
        DriveCard::New { refused, .. } | DriveCard::OneComputer { refused, .. } => *refused,
        _ => None,
    }
}

fn keepers_of(card: &DriveCard) -> &[DriveKeeper] {
    match card {
        DriveCard::New { keepers, .. } => keepers,
        _ => &[],
    }
}

/// Whether `answer` gives a name, which leaves the card up.
pub(crate) fn is_a_name(answer: &DriveCardAnswer) -> bool {
    matches!(
        answer,
        DriveCardAnswer::Named(_) | DriveCardAnswer::NamedFor { .. }
    )
}

/// The field a name is typed in, on either card, and what is said under it.
pub(crate) const NAME_STYLE: &str = "
.lifted { box-shadow: var(--door-shadow); padding: var(--space-4); gap: var(--space-3); }
.note, .settings { --color-text: var(--door-text); --color-text-secondary: var(--door-text-quiet);
  --color-text-tertiary: var(--door-text-quiet); }
.field, .naming { min-width: 0; }
.field { flex: none; }
.label { margin: 0 0 var(--space-1); color: var(--door-text-quiet); }
.well { display: flex; align-items: center; box-sizing: border-box; min-height: var(--space-10);
  padding: var(--space-1) var(--space-3); background: var(--door-field);
  border: var(--border-hairline) solid var(--door-field-edge); border-radius: var(--input-radius);
  font-size: var(--text-callout); }
.on { border-color: var(--door-primary); box-shadow: 0 0 0 2px var(--door-quiet); }
.refused { flex: none; color: var(--door-text); overflow-wrap: anywhere;
  font-size: var(--text-footnote); line-height: var(--leading-footnote); }
.settings .refused { margin: calc(-1 * var(--space-1)) var(--space-2) var(--space-3); }
.keepers { flex: none; }
.keeper { display: flex; gap: var(--space-3); padding: var(--space-3);
  border: var(--border-hairline) solid var(--door-field-edge); border-radius: var(--input-radius);
  background: var(--door-field); font-size: var(--text-callout);
  line-height: var(--leading-callout); }
.keeper + .keeper { margin-top: var(--space-2); }
.keeper .more { color: var(--door-text-quiet); font-size: var(--text-footnote);
  line-height: var(--leading-footnote); }
.mark { flex: none; box-sizing: border-box; width: 16px; height: 16px; margin-top: 3px;
  border: 1.5px solid var(--door-text-quiet); border-radius: var(--radius-full); }
.chosen, .at { border-color: var(--door-primary); }
.chosen .mark { border: 5px solid var(--door-primary); }
.at { box-shadow: 0 0 0 2px var(--door-quiet); }
.acts { display: flex; margin-top: var(--space-2); }
.shut { background: var(--door-shut); color: var(--door-shut-text); }
.naming { flex: 1; margin-left: calc(-1 * var(--space-2)); }
.naming .label { display: none; }
.naming .well { padding: var(--space-1) var(--space-2); font-size: var(--settings-title);
  font-weight: var(--weight-semibold); line-height: var(--leading-heading); }
";

/// The pencil beside a name that can be changed. Its ink is written on it: Blitz draws an `<svg>`
/// with no stylesheet.
fn pencil(theme: Theme, contrast: Contrast) -> String {
    let tokens = match (contrast, theme) {
        (Contrast::Standard, Theme::Light) => crate::light_tokens(TOKENS_CSS),
        (Contrast::Standard, Theme::Dark) => crate::root_tokens(TOKENS_CSS),
        (Contrast::More, theme) => crate::more_tokens(TOKENS_CSS, theme),
    };
    let ink = crate::resolve_token(&tokens, "--door-text-quiet").unwrap_or_default();
    format!(
        "<svg class=\"pencil\" viewBox=\"0 0 16 16\" fill=\"none\"><path d=\"M10.6 2.9l2.5 2.5M2.5 \
         13.5l.6-3.1 8-8a1.2 1.2 0 0 1 1.7 0l.8.8a1.2 1.2 0 0 1 0 1.7l-8 8z\" stroke=\"{ink}\" \
         stroke-width=\"1.5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>"
    )
}

/// A size in decimal units to one place, as Files says one: `820 bytes`, `2.3 MB`.
fn size(bytes: u64) -> String {
    match bytes {
        1 => return "1 byte".to_owned(),
        0..=999 => return format!("{bytes} bytes"),
        _ => {}
    }
    let mut unit = 1000u128;
    for name in ["kB", "MB", "GB", "TB"] {
        // In tenths, rounded before the unit is chosen, so that none reads `1000.0`.
        let tenths = (u128::from(bytes) * 10 + unit / 2) / unit;
        if tenths < 10_000 || name == "TB" {
            return format!("{}.{} {name}", tenths / 10, tenths % 10);
        }
        unit *= 1000;
    }
    unreachable!("a terabyte is the last unit")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::field::Step;
    use crate::pick::Note;
    use kotton_wire::ipc::SecretText;

    const SIZE: (u32, u32) = (1280, 700);

    fn new_drive(refused: Option<DriveNameRefusal>) -> DriveCard {
        listing(refused, &[])
    }

    fn listing(refused: Option<DriveNameRefusal>, keepers: &[DriveKeeper]) -> DriveCard {
        DriveCard::New {
            refused,
            keepers: keepers.to_vec(),
        }
    }

    const BOTH: [DriveKeeper; 2] = [DriveKeeper::ThisComputer, DriveKeeper::OnlyThisComputer];

    fn named_for(name: &str, keeper: DriveKeeper) -> Option<DriveCardAnswer> {
        let name = SecretText::new(name);
        Some(DriveCardAnswer::NamedFor { name, keeper })
    }

    fn one(name: &str, space_used: Option<u64>) -> DriveCard {
        DriveCard::OneComputer {
            name: SecretText::new(name),
            space_used,
            refused: None,
        }
    }

    pub(crate) fn lay_out(note: &mut Note, theme: Theme) {
        note.lay_out(SIZE, 1.0, theme, Contrast::Standard, 0.0);
    }

    pub(crate) fn up(card: DriveCard) -> Note {
        let mut note = Note::drive(card);
        lay_out(&mut note, Theme::Light);
        note.seen(0.0);
        note
    }

    pub(crate) fn with<T>(
        note: &Note,
        selector: &str,
        read: impl Fn(&blitz_dom::Node) -> T,
    ) -> Vec<T> {
        let doc = note.doc.as_ref().unwrap().inner();
        let found = doc.query_selector_all(selector).unwrap();
        found
            .iter()
            .map(|id| read(doc.get_node(*id).unwrap()))
            .collect()
    }

    pub(crate) fn said(note: &Note, selector: &str) -> Vec<String> {
        with(note, selector, |node| node.text_content())
    }

    /// Left, top, right and bottom of what `selector` finds first.
    pub(crate) fn rect(note: &Note, selector: &str) -> (f32, f32, f32, f32) {
        with(note, selector, |node| {
            let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
            (at.x, at.y, at.x + size.width, at.y + size.height)
        })[0]
    }

    pub(crate) fn click(note: &mut Note, selector: &str) {
        let (x0, y0, x1, y1) = rect(note, selector);
        let at = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        note.press(at, 9.0);
        assert_eq!(note.release_at(at), None);
        lay_out(note, Theme::Light);
    }

    pub(crate) fn key(note: &mut Note, key: PromptKey) {
        note.typed(&key, None, false, 9.0);
        lay_out(note, Theme::Light);
    }

    pub(crate) fn text(note: &mut Note, text: &str) {
        key(note, PromptKey::Text(text.into()));
    }

    #[test]
    fn the_new_drive_card_has_a_name_field_and_two_buttons_and_names_no_app() {
        let mut note = up(new_drive(None));
        assert_eq!(said(&note, ".heading"), ["New drive"]);
        assert_eq!(said(&note, ".label"), ["Name"]);
        assert_eq!(said(&note, ".act"), ["Cancel", "Make drive"]);
        assert!(note.takes_text(), "the field has the focus");
        assert!(note.caret().is_some());
        text(&mut note, "Letters");
        assert_eq!(said(&note, ".typed"), ["Letters"]);
        // What is on it, and no more: the app that asked is not said.
        let all = said(&note, "[role=dialog]").concat();
        assert_eq!(all, "New driveNameLettersCancelMake drive");
        let (a, b) = (rect(&note, ".cancel"), rect(&note, ".choose"));
        assert!(a.2 < b.0 && (a.1, a.3) == (b.1, b.3), "side by side");
        assert_eq!(a.2 - a.0, b.2 - b.0);
    }

    /// **A card that lists who can keep the drive sends nothing until one is chosen**, and then sends
    /// the name with the one that is. Nothing is chosen beforehand.
    #[test]
    fn a_drive_goes_to_the_keeper_that_was_chosen_and_to_none_before() {
        let mut note = up(listing(None, &BOTH));
        assert_eq!(
            said(&note, "[role=dialog]").concat(),
            "New driveName\u{a0}Which computer keeps itThis computer\u{2019}s hostThe only full copy \
             is on this computer.Only this computerCancelMake drive"
        );
        assert!(note.takes_text(), "the name has the focus");
        text(&mut note, "Letters");
        assert!(said(&note, ".chosen").is_empty());
        for act in [
            |note: &mut Note| click(note, ".choose"),
            |note: &mut Note| {
                click(note, ".well");
                key(note, PromptKey::Enter);
            },
        ] {
            act(&mut note);
            assert_eq!(said(&note, ".shut"), ["Make drive"]);
            assert_eq!(note.drive_said(), None);
            assert_eq!(
                with(&note, "#keeper-0.at", |_| ()).len(),
                1,
                "it is asked for"
            );
        }
        for (n, keeper) in BOTH.into_iter().enumerate() {
            click(&mut note, &format!("#keeper-{n}"));
            assert_eq!(with(&note, ".chosen", |_| ()).len(), 1);
            assert_eq!(with(&note, &format!("#keeper-{n}.chosen"), |_| ()).len(), 1);
            assert_eq!(note.drive_said(), None, "a choice is not the act");
            assert!(said(&note, ".shut").is_empty() && note.takes_text());
            click(&mut note, ".choose");
            assert_eq!(note.drive_said(), named_for("Letters", keeper));
            // What was sent stays what is shown until it is answered.
            click(&mut note, &format!("#keeper-{}", 1 - n));
            assert_eq!(with(&note, &format!("#keeper-{n}.chosen"), |_| ()).len(), 1);
            note.drive_is_now(listing(Some(DriveNameRefusal::Taken), &BOTH));
            lay_out(&mut note, Theme::Light);
            assert_eq!(said(&note, ".refused").len(), 1);
            assert_eq!(with(&note, &format!("#keeper-{n}.chosen"), |_| ()).len(), 1);
        }
        // One that is not offered any more is not chosen, and with no list the name goes alone.
        note.drive_is_now(listing(None, &BOTH[..1]));
        lay_out(&mut note, Theme::Light);
        assert!(said(&note, ".chosen").is_empty());
        assert_eq!(said(&note, ".shut"), ["Make drive"]);
        note.drive_is_now(new_drive(None));
        lay_out(&mut note, Theme::Light);
        click(&mut note, ".choose");
        let alone = DriveCardAnswer::Named(SecretText::new("Letters"));
        assert_eq!(note.drive_said(), Some(alone));
    }

    /// By the keyboard alone: Enter in the name goes to the list, and Tab goes round it all.
    #[test]
    fn a_keeper_is_chosen_with_the_keyboard() {
        let tab = || PromptKey::Tab { back: false };
        let mut note = up(listing(None, &BOTH));
        text(&mut note, "Letters");
        key(&mut note, PromptKey::Enter);
        key(&mut note, tab());
        note.typed(&PromptKey::Enter, None, true, 9.0);
        lay_out(&mut note, Theme::Light);
        assert!(said(&note, ".chosen").is_empty(), "it is held down");
        text(&mut note, " ");
        assert_eq!(said(&note, ".chosen"), ["Only this computer"]);
        key(&mut note, tab());
        assert_eq!(with(&note, ".on-cancel", |_| ()).len(), 1);
        key(&mut note, tab());
        key(&mut note, PromptKey::Enter);
        let sent = named_for("Letters", DriveKeeper::OnlyThisComputer);
        assert_eq!(note.drive_said(), sent);
        key(&mut note, tab());
        assert!(note.takes_text(), "and round again");
        key(&mut note, PromptKey::Escape);
        assert_eq!(note.drive_said(), Some(DriveCardAnswer::Closed));
    }

    #[test]
    fn the_one_computer_card_has_its_two_rows_and_no_host_and_no_eject() {
        let note = up(one("My PC", Some(1_200_000_000)));
        let all = said(&note, "[role=dialog]").concat();
        assert_eq!(
            all,
            "My PCDone1 copy, on this computerFiles and Trash1.2 GB"
        );
        assert_eq!(with(&note, ".box", |_| ()).len(), 1);
        assert_eq!(with(&note, ".row", |_| ()).len(), 2);
        assert_eq!(with(&note, ".chevron", |_| ()).len(), 1);
        assert_eq!(with(&note, ".title .pencil", |_| ()).len(), 1);
        let (title, done, group) = (
            rect(&note, ".title"),
            rect(&note, ".done"),
            rect(&note, ".box"),
        );
        assert!(title.2 < done.0 && done.3 <= group.1);
        assert!(!note.takes_text() && note.caret().is_none());
        assert_eq!(with(&note, ".ring", |_| ()).len(), 0);
    }

    #[test]
    fn the_copies_row_opens_in_place_and_says_what_one_copy_means() {
        let mut note = up(one("My PC", None));
        let shut = rect(&note, ".copies");
        let height = |r: (f32, f32, f32, f32)| r.3 - r.1;
        let chevron = |note: &Note| {
            with(note, ".chevron", |c| {
                c.primary_styles().unwrap().clone_transform()
            })
        };
        let points = chevron(&note);
        click(&mut note, ".copies");
        assert_eq!(
            said(&note, ".copies .more"),
            ["Everything in this drive is on this computer and nowhere else. If this computer is \
              lost or breaks, these files are gone."]
        );
        assert!(height(rect(&note, ".copies")) > height(shut) + 20.0);
        assert!(chevron(&note) != points, "the chevron turned");
        assert_eq!(with(&note, ".row", |_| ()).len(), 2);
        click(&mut note, ".copies");
        assert!(said(&note, ".more").is_empty());
        assert_eq!(height(rect(&note, ".copies")), height(shut));
        assert!(chevron(&note) == points);
        // By the keyboard: past the title.
        key(&mut note, PromptKey::Tab { back: false });
        key(&mut note, PromptKey::Tab { back: false });
        key(&mut note, PromptKey::Enter);
        assert_eq!(said(&note, ".more").len(), 1);
        text(&mut note, " ");
        assert!(said(&note, ".more").is_empty());
        assert_eq!(note.drive_said(), None, "the daemon is told nothing of it");
    }

    #[test]
    fn the_space_row_has_no_number_until_it_is_told_one() {
        let mut note = up(one("My PC", None));
        assert_eq!(said(&note, ".space"), [""]);
        note.drive_is_now(one("My PC", Some(0)));
        lay_out(&mut note, Theme::Light);
        assert_eq!(said(&note, ".space"), ["0 bytes"]);
        for (bytes, says) in [
            (1, "1 byte"),
            (820, "820 bytes"),
            (1000, "1.0 kB"),
            (24_060, "24.1 kB"),
            (999_949, "999.9 kB"),
            (999_950, "1.0 MB"),
            (1_249_999_999, "1.2 GB"),
            (3_000_000_000_000, "3.0 TB"),
            (u64::MAX, "18446744.1 TB"),
        ] {
            assert_eq!(size(bytes), says);
        }
    }

    /// **In both themes a box is lighter than the ground it is on**, in pixels, and the cards name no
    /// colour of their own.
    #[test]
    fn the_boxes_are_lighter_than_the_ground_in_dark() {
        for theme in [Theme::Light, Theme::Dark] {
            let drive = Drive::new(one("My PC", Some(1)));
            let page = drive.html(theme, Contrast::Standard);
            let note = up(one("My PC", Some(1)));
            let buf = crate::through_blitz::render_at(&page, SIZE.0, SIZE.1);
            let at = |x: f32, y: f32| {
                let at = (y as u32 * SIZE.0 + x as u32) as usize * 4;
                [buf[at], buf[at + 1], buf[at + 2]].map(u32::from)
            };
            let group = rect(&note, ".box");
            let ground = at(group.0 - 6.0, (group.1 + group.3) / 2.0);
            let on_the_box = at(group.0 + 4.0, (group.1 + group.3) / 2.0);
            assert!(
                on_the_box.iter().sum::<u32>() > ground.iter().sum::<u32>(),
                "{on_the_box:?} on {ground:?}"
            );
        }
        for style in [SETTINGS_STYLE, NAME_STYLE] {
            assert!(!style.contains('#') && !style.contains("rgb"), "{style}");
        }
    }

    /// **Every word on a settings card is at least 4.5 to 1 with what is behind it.**
    #[test]
    fn the_words_on_a_settings_card_are_readable() {
        let luminance = |c: peniko::Color| {
            let [r, g, b, _] = c.components.map(|c| match c {
                c if c <= 0.04045 => c / 12.92,
                c => ((c + 0.055) / 1.055).powf(2.4),
            });
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for tokens in [
            crate::light_tokens(TOKENS_CSS),
            crate::root_tokens(TOKENS_CSS),
            crate::more_tokens(TOKENS_CSS, Theme::Light),
            crate::more_tokens(TOKENS_CSS, Theme::Dark),
        ] {
            let token = |name: &str| {
                luminance(
                    crate::parse_color(&crate::resolve_token(&tokens, name).unwrap()).unwrap(),
                )
            };
            for behind in ["--settings-ground", "--settings-box"] {
                for words in ["--door-text", "--door-text-quiet", "--door-primary"] {
                    let (a, b) = (token(words), token(behind));
                    let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                    assert!(ratio >= 4.5, "{words} on {behind}: {ratio}");
                }
            }
        }
    }

    const SELECTED: &str = ".naming .typed.selected";

    /// A card about a drive called Letters, with its title a field.
    fn naming() -> Note {
        let mut note = up(one("Letters", None));
        click(&mut note, ".title");
        note
    }

    /// The name is selected whether a click or Enter made the title a field, and Escape leaves it
    /// as it was. The New drive card's field starts empty, with nothing selected.
    #[test]
    fn the_title_field_starts_with_the_whole_name_selected() {
        let mut by_key = up(one("Letters", None));
        key(&mut by_key, PromptKey::Tab { back: false });
        key(&mut by_key, PromptKey::Enter);
        for mut note in [naming(), by_key] {
            assert_eq!(said(&note, SELECTED), ["Letters"]);
            assert_eq!(said(&note, ".caret.hidden").len(), 1);
            assert!(note.caret().is_some(), "an input method is told where");
            key(&mut note, PromptKey::Escape);
            assert_eq!(said(&note, ".title"), ["Letters"]);
            assert_eq!(note.drive_said(), None);
        }
        let mut note = up(new_drive(None));
        text(&mut note, "a");
        assert_eq!(said(&note, ".typed"), ["a"]);
        assert!(said(&note, ".selected").is_empty());
    }

    /// So does a paste, and text being composed, which leaves the name as it was where it is cancelled.
    /// Backspace and Delete empty the field.
    #[test]
    fn the_first_letter_typed_replaces_a_selected_name() {
        let mut note = naming();
        text(&mut note, "N");
        text(&mut note, "o");
        assert_eq!(said(&note, ".naming .typed"), ["No"]);
        assert!(said(&note, SELECTED).is_empty());

        let mut note = naming();
        note.typed(&PromptKey::Paste, Some("Notes".into()), false, 9.0);
        lay_out(&mut note, Theme::Light);
        assert_eq!(said(&note, ".naming .typed"), ["Notes"]);

        let mut note = naming();
        // An input method that composes nothing yet, and one that does.
        key(&mut note, PromptKey::Composing(Held::default(), None));
        assert_eq!(said(&note, SELECTED), ["Letters"]);
        key(&mut note, PromptKey::Composing("ni".into(), Some(2)));
        assert_eq!(said(&note, ".composing"), ["ni"]);
        assert!(said(&note, ".typed").is_empty());
        text(&mut note, "你");
        assert_eq!(said(&note, ".naming .typed"), ["你"]);
        key(&mut note, PromptKey::SelectAll);
        key(&mut note, PromptKey::Composing("ni".into(), Some(2)));
        key(&mut note, PromptKey::Composing(Held::default(), None));
        assert_eq!(said(&note, SELECTED), ["你"]);
        assert!(said(&note, ".composing").is_empty());

        for empties in [PromptKey::Backspace, PromptKey::Delete] {
            let mut note = naming();
            key(&mut note, empties);
            assert!(said(&note, ".typed").is_empty());
        }
    }

    /// **An emptied title is not sent, and says that a drive needs a name**, for Enter, for Done and
    /// for a click elsewhere on the card. The field stays, and Escape puts the old name back.
    #[test]
    fn an_empty_name_says_a_drive_needs_one() {
        let by_enter = |note: &mut Note| key(note, PromptKey::Enter);
        let by_done = |note: &mut Note| click(note, ".done");
        let elsewhere = |note: &mut Note| click(note, ".space");
        for asks in [by_enter, by_done, elsewhere] as [fn(&mut Note); 3] {
            for typed in ["", "  "] {
                let mut note = naming();
                key(&mut note, PromptKey::Backspace);
                text(&mut note, typed);
                for _ in ["at first", "and again"] {
                    asks(&mut note);
                    assert_eq!(said(&note, ".refused"), ["A drive needs a name."]);
                    assert!(note.takes_text(), "the field is there and has the focus");
                    assert_eq!(note.drive_said(), None);
                }
                key(&mut note, PromptKey::Escape);
                assert_eq!(said(&note, ".title"), ["Letters"]);
                assert!(said(&note, ".refused").is_empty());
                assert_eq!(note.drive_said(), None);
            }
        }
        // The answer to a name that was sent before is not one to the empty field.
        let mut note = naming();
        text(&mut note, "Notes");
        key(&mut note, PromptKey::Enter);
        assert!(note.drive_said().is_some());
        key(&mut note, PromptKey::SelectAll);
        key(&mut note, PromptKey::Delete);
        click(&mut note, ".done");
        note.drive_is_now(one("Notes", None));
        lay_out(&mut note, Theme::Light);
        assert_eq!(said(&note, ".refused"), ["A drive needs a name."]);
        assert_eq!(note.drive_said(), None);
        key(&mut note, PromptKey::Escape);
        assert_eq!(said(&note, ".title"), ["Notes"]);
    }

    /// **What was said of a name goes when the name changes**, on either card, and not when the caret
    /// moves or something is selected.
    #[test]
    fn a_refusal_goes_when_the_name_is_typed_again() {
        let changes = [
            (PromptKey::Text("s".into()), None),
            (PromptKey::Paste, Some("s")),
            (PromptKey::Backspace, None),
        ];
        for (change, pasted) in changes {
            for renames in [true, false] {
                let mut note = if renames {
                    naming()
                } else {
                    up(new_drive(None))
                };
                text(&mut note, "Notes");
                key(&mut note, PromptKey::Enter);
                assert!(note.drive_said().is_some());
                let refused = Some(DriveNameRefusal::Taken);
                note.drive_is_now(if renames {
                    DriveCard::OneComputer {
                        name: SecretText::new("Letters"),
                        space_used: None,
                        refused,
                    }
                } else {
                    new_drive(refused)
                });
                for stays in [
                    PromptKey::Left,
                    PromptKey::Select(Step::Home),
                    PromptKey::Composing("ni".into(), None),
                    PromptKey::Composing(Held::default(), None),
                ] {
                    key(&mut note, stays);
                    assert_eq!(said(&note, ".refused").len(), 1);
                }
                note.typed(&change, pasted.map(Held::from), false, 9.0);
                lay_out(&mut note, Theme::Light);
                assert!(said(&note, ".refused").is_empty(), "{change:?}");
                assert_eq!(note.drive_said(), None);
            }
        }
    }

    /// **What is being composed is no part of the name that is sent**, and takes nothing out of it, for
    /// Enter, Make drive, Done and a click elsewhere on the card, also after a key that would change the
    /// name.
    #[test]
    fn a_name_sent_while_text_is_composed_is_the_name_before_it() {
        let by_enter = |note: &mut Note| key(note, PromptKey::Enter);
        let by_done = |note: &mut Note| click(note, ".done");
        let elsewhere = |note: &mut Note| click(note, ".space");
        let by_make = |note: &mut Note| click(note, ".choose");
        let renaming = [by_enter, by_done, elsewhere] as [fn(&mut Note); 3];
        let making = [by_enter, by_make] as [fn(&mut Note); 2];
        let acts = renaming.map(|act| (true, act)).into_iter();
        let acts = acts.chain(making.map(|act| (false, act)));
        for (renames, sends) in acts {
            for (typed, sent) in [("Letters", None), ("Letters!", Some("Letters!"))] {
                for meanwhile in [PromptKey::Backspace, PromptKey::Delete, PromptKey::Left] {
                    let (mut note, sent) = if renames {
                        (naming(), sent)
                    } else {
                        (up(new_drive(None)), Some(typed))
                    };
                    text(&mut note, typed);
                    key(&mut note, PromptKey::Select(Step::Left));
                    key(&mut note, PromptKey::Select(Step::Left));
                    key(&mut note, PromptKey::Composing("ni".into(), None));
                    key(&mut note, meanwhile);
                    assert_eq!(said(&note, ".composing"), ["ni"]);
                    sends(&mut note);
                    assert!(said(&note, ".composing").is_empty());
                    let named = match note.drive_said() {
                        Some(DriveCardAnswer::Named(name)) => Some(name.expose().to_owned()),
                        _ => None,
                    };
                    assert_eq!(named.as_deref(), sent);
                }
            }
        }
    }

    /// **A key held on the title opens the field and types nothing in it**, also where an input
    /// method says that it begins. Once it is let go of, it types.
    #[test]
    fn a_space_held_on_the_title_keeps_the_name_selected() {
        let mut note = up(one("Letters", None));
        key(&mut note, PromptKey::Tab { back: false });
        text(&mut note, " ");
        for begins in [false, true] {
            if begins {
                key(&mut note, PromptKey::Composing(Held::default(), None));
            }
            for _ in 0..3 {
                note.typed(&PromptKey::Text(" ".into()), None, true, 9.0);
                lay_out(&mut note, Theme::Light);
                assert_eq!(said(&note, SELECTED), ["Letters"]);
            }
        }
        text(&mut note, "a");
        note.typed(&PromptKey::Text("a".into()), None, true, 9.0);
        lay_out(&mut note, Theme::Light);
        assert_eq!(said(&note, ".typed"), ["aa"]);
        // Text an input method composes is not the held key's.
        let mut note = up(one("Letters", None));
        key(&mut note, PromptKey::Tab { back: false });
        text(&mut note, " ");
        key(&mut note, PromptKey::Composing("ni".into(), None));
        assert_eq!(said(&note, ".composing"), ["ni"]);
    }

    /// Left and Home leave the caret before it, Right and End after it, and a click where it is.
    #[test]
    fn an_arrow_key_drops_the_selection_and_keeps_the_name() {
        for (moves, then) in [
            (PromptKey::Left, "-Letters"),
            (PromptKey::Home, "-Letters"),
            (PromptKey::Right, "Letters-"),
            (PromptKey::End, "Letters-"),
        ] {
            let mut note = naming();
            key(&mut note, moves);
            assert!(said(&note, SELECTED).is_empty());
            assert_eq!(said(&note, ".naming .typed"), ["Letters"]);
            text(&mut note, "-");
            assert_eq!(said(&note, ".naming .typed").concat(), then);
        }
        let mut note = naming();
        let typed = rect(&note, ".naming .line");
        // Just inside its first letter.
        let at = (typed.0 + 1.0, (typed.1 + typed.3) / 2.0);
        note.press(at, 9.0);
        lay_out(&mut note, Theme::Light);
        assert!(said(&note, SELECTED).is_empty());
        // The second press of a double click, and what is typed in the place of the word.
        note.press(at, 9.2);
        assert_eq!(note.release_at(at), None);
        lay_out(&mut note, Theme::Light);
        assert_eq!(said(&note, SELECTED), ["Letters"]);
        assert_eq!(note.drive_said(), None);
        key(&mut note, PromptKey::Left);
        text(&mut note, "-");
        assert_eq!(said(&note, ".naming .typed").concat(), "-Letters");
    }

    /// **A name is text wherever it is drawn**: in the title, in its field and in a refusal.
    #[test]
    fn a_name_brings_no_markup_to_the_card() {
        let odd = "<b class=\"act\">a</b> &amp; \"";
        let mut note = up(one(odd, None));
        assert_eq!(said(&note, ".title"), [odd]);
        click(&mut note, ".title");
        assert_eq!(said(&note, ".naming .typed"), [odd]);
        key(&mut note, PromptKey::End);
        text(&mut note, "<i>");
        key(&mut note, PromptKey::Enter);
        note.drive_is_now(DriveCard::OneComputer {
            name: SecretText::new(odd),
            space_used: None,
            refused: Some(DriveNameRefusal::Taken),
        });
        lay_out(&mut note, Theme::Light);
        assert_eq!(
            said(&note, ".refused"),
            [format!("You already have a drive called “{odd}<i>”.")]
        );
        assert!(with(&note, "b, i, .act", |_| ()).is_empty());

        // What would turn or hide text is marked, as in a file's name.
        let note = up(one("a\u{202e}b\u{200b}", None));
        assert_eq!(said(&note, ".title"), ["a\u{fffd}b\u{fffd}"]);
    }

    /// The longest names there can be stay inside the card, in the smallest window too.
    #[test]
    fn the_longest_name_fits() {
        let long = "W".repeat(128);
        for (card, rename) in [
            (one(&long, Some(u64::MAX)), false),
            (one(&long, None), true),
            (new_drive(None), false),
            (listing(Some(DriveNameRefusal::Taken), &BOTH), false),
        ] {
            let mut note = up(card);
            if rename {
                click(&mut note, ".title");
                key(&mut note, PromptKey::End);
            }
            if note.takes_text() {
                text(&mut note, &long);
            }
            note.lay_out(
                crate::MIN_WINDOW,
                1.0,
                Theme::Light,
                Contrast::Standard,
                0.0,
            );
            let card = rect(&note, "[role=dialog]");
            assert!(card.1 >= 0.0 && card.3 <= crate::MIN_WINDOW.1 as f32);
            for selector in [
                ".close", ".title", ".naming", ".well", ".box", ".keeper", ".choose",
            ] {
                for (at, size) in with(&note, selector, |node| {
                    (node.absolute_position(0.0, 0.0), node.final_layout().size)
                }) {
                    let ends = (at.x + size.width, at.y + size.height);
                    assert!(at.x >= card.0 && ends.0 <= card.2, "{selector}");
                    assert!(at.y >= card.1 && ends.1 <= card.3, "{selector}");
                }
            }
        }
    }

    /// **A name too long for the title ends in "…"**, cut between two characters, with what follows
    /// its last dot kept. The title is one line, whole where there is room, and "Done" stays beside it.
    #[test]
    fn a_long_name_in_the_title_ends_in_an_ellipsis() {
        let line = |note: &Note| {
            let title = rect(note, ".title");
            title.3 - title.1
        };
        let one_line = line(&up(one("My PC", None)));
        let cut = |name: &str| {
            let note = up(one(name, None));
            assert_eq!(line(&note), one_line, "{name}");
            let (title, pencil) = (rect(&note, ".title"), rect(&note, ".pencil"));
            let (words, done) = (rect(&note, ".title span"), rect(&note, ".done"));
            assert!(words.2 <= pencil.0 && pencil.2 <= title.2 && title.2 < done.0);
            assert!(done.2 <= rect(&note, ".top").2);
            said(&note, ".title").concat()
        };
        assert_eq!(cut("Letters"), "Letters");
        for letter in ["W", "i", "é", "e\u{301}", "🇫🇷"] {
            for name in [letter.repeat(100), format!("{}.old", letter.repeat(100))] {
                let drawn = cut(&name);
                let (head, end) = drawn.split_once('…').expect("it is cut");
                assert_eq!(end, if name.ends_with(".old") { ".old" } else { "" });
                let kept = head.len() / letter.len();
                assert!(kept > 1 && letter.repeat(kept) == head, "{drawn}");
            }
        }

        // A smaller window cuts it shorter, and a larger one gives it back.
        let at = |note: &mut Note, width| {
            let size = (width, SIZE.1);
            note.lay_out(size, 1.0, Theme::Light, Contrast::Standard, 0.0);
            said(note, ".title").concat()
        };
        let name = "Letters to my sister";
        let mut note = up(one(name, None));
        let short = at(&mut note, 260);
        assert!(short.starts_with("Let") && short.ends_with('…'), "{short}");
        assert_eq!(at(&mut note, SIZE.0), name);
        // What follows the dot is not kept where there is no room for it.
        let mut note = up(one(&format!("W.{}", "W".repeat(15)), None));
        let short = at(&mut note, 300);
        assert!(
            short.starts_with("W.WW") && short.ends_with("W…"),
            "{short}"
        );
    }

    /// No word a person reads on either card is one of ours.
    #[test]
    fn the_cards_say_nothing_in_our_own_words() {
        let mut said = NEEDS_A_NAME.to_owned();
        for why in [
            DriveNameRefusal::Taken,
            DriveNameRefusal::TooLong,
            DriveNameRefusal::NotUsable,
            DriveNameRefusal::Failed,
        ] {
            let mut shown = up(one("My PC", None));
            click(&mut shown, ".copies");
            said += &with(&shown, "[role=dialog]", |n| n.text_content()).concat();
            for drive in [Drive::new(new_drive(None)), Drive::new(one("My PC", None))] {
                said += &drive.words(why);
            }
        }
        let listed = up(listing(None, &BOTH));
        said += &with(&listed, "[role=dialog]", |n| n.text_content()).concat();
        let said = said.to_lowercase();
        for word in ["vault", "keeper", "kept", "storage", "eject"] {
            assert!(!said.contains(word), "{word}");
        }
    }
}
