// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The two cards about a drive a host keeps**: the one that adds it on this computer, and the one
//! that shows it once it is added, gives it another host and ejects it.
//!
//! Each is held by [`crate::pick::Note`], as the cards of `drive.rs` are. Nothing is typed on either.

use blitz_dom::{BaseDocument, Document};
use kotton_wire::kuid_ipc::{CopiesAsked, DriveCard, DriveCardAnswer, DriveHolds};

use crate::drive::{Drive, NAME_STYLE};
use crate::field::{Focus, Form, PromptKey, Said};
use crate::pick::{drawn_name, is_on, page, CARD_STYLE};
use crate::settings::SETTINGS_STYLE;
use crate::{escaped, Contrast, Theme};

/// The ways to hold a drive, in the order the card that adds it lists them.
const HOLDS: [(DriveHolds, &str); 2] = [
    (DriveHolds::All, "Keep all of it"),
    (DriveHolds::WhenNeeded, "Open when needed"),
];

/// Cancel where the drive's own card asks before it ejects. It is the one choice of the form there.
const BACK: Focus = Focus::Choice(0);

/// The row that gives the drive another host. It is the one choice of the form while nothing is asked.
const CHANGE: Focus = Focus::Choice(0);

/// What of a card a point is on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// Done, or Cancel on the card that adds.
    Close,
    /// Cancel, where Eject asks.
    Back,
    /// Add, or Eject where it asks.
    Act,
    /// The row that ejects.
    Eject,
    /// The row that gives the drive another host.
    Change,
    /// A way to hold the drive, by its place in [`HOLDS`].
    Holds(usize),
}

/// A card about a drive a host keeps, and what was chosen on it.
pub(crate) struct Hosted {
    /// As the daemon said it last.
    card: DriveCard,
    /// It has no field, and says which button the keyboard is on.
    form: Form,
    /// How the drive is to be held, once the person has said.
    chosen: Option<DriveHolds>,
    /// Eject was pressed where the host has not shown it holds everything: the card says so, and
    /// Eject is pressed again or Cancel is.
    asking: bool,
    /// What the left button went down on, while it is down.
    pressed: Option<Part>,
    /// What the person did, until it is told.
    said: Option<DriveCardAnswer>,
    changes: u64,
}

impl Hosted {
    /// The card, where it is one of these two.
    pub(crate) fn of(card: &DriveCard) -> Option<Self> {
        let mut form = Form::new(Vec::new());
        let mut chosen = None;
        match card {
            DriveCard::Add { after_recovery, .. } => {
                form.set_choices(HOLDS.len());
                chosen = after_recovery.then_some(DriveHolds::All);
            }
            DriveCard::Shared { can_eject, .. } => {
                if !can_eject {
                    form = form.only_acts();
                }
                form.set_choices(1);
            }
            DriveCard::New { .. } | DriveCard::OneComputer { .. } => return None,
        }
        Some(Self {
            card: card.clone(),
            form,
            chosen,
            asking: false,
            pressed: None,
            said: None,
            changes: 0,
        })
    }

    /// Another number whenever it may be drawn differently.
    pub(crate) fn revision(&self) -> u64 {
        self.changes + self.form.revision()
    }

    /// What the person did since this was asked last.
    pub(crate) fn said(&mut self) -> Option<DriveCardAnswer> {
        self.said.take()
    }

    /// Whether Eject was pressed and asks first.
    pub(crate) fn is_asking(&self) -> bool {
        self.asking
    }

    /// Something is over the card: a press is let go of.
    pub(crate) fn covered(&mut self) {
        self.pressed = None;
    }

    /// The daemon says what is on the card from now. What was chosen stays, and a card does not
    /// become the other one.
    pub(crate) fn now(&mut self, card: &DriveCard) {
        if std::mem::discriminant(card) != std::mem::discriminant(&self.card) {
            return;
        }
        if let Some(new) = Self::of(card) {
            *self = Self {
                chosen: self.chosen.or(new.chosen),
                // The new form counts its changes from none.
                changes: self.changes + (1 << 32),
                ..new
            };
        }
    }

    fn adds(&self) -> bool {
        matches!(self.card, DriveCard::Add { .. })
    }

    /// Add, once a way to hold the drive is chosen. Before that the keyboard goes to the two ways.
    fn add(&mut self) {
        match self.chosen {
            Some(holds) => self.said = Some(DriveCardAnswer::Add(holds)),
            None => self.form.focus_on(Focus::Choice(0)),
        }
    }

    /// Eject. Where something has not reached the host the card says so first, with the keyboard on
    /// Cancel.
    fn eject(&mut self) {
        match self.card {
            DriveCard::Shared {
                can_eject: true,
                unsent: true,
                ..
            } if !self.asking => {
                self.asking = true;
                self.form.focus_on(BACK);
            }
            DriveCard::Shared {
                can_eject: true, ..
            } => self.said = Some(DriveCardAnswer::Eject),
            _ => {}
        }
    }

    /// Change host. What follows is asked on cards of its own ([`crate::door`]).
    fn change_host(&mut self) {
        self.said = Some(DriveCardAnswer::ChangeHost);
    }

    /// Cancel, where Eject asks: the card is as it was.
    fn go_back(&mut self) {
        self.asking = false;
        self.form.focus_on(Focus::Nowhere);
    }

    /// **A key.** What acts does once the card has `settled` and not while the key is held down;
    /// Escape and what closes the card need not wait.
    pub(crate) fn key(&mut self, key: &PromptKey, repeat: bool, settled: bool) {
        self.changes += 1;
        let said = self.form.key(key);
        if repeat {
            return;
        }
        match said {
            Said::Escape if self.asking => self.go_back(),
            Said::Escape => self.said = Some(DriveCardAnswer::Closed),
            Said::Choice(_) if self.asking && settled => self.go_back(),
            Said::Choice(_) if !self.adds() && settled => self.change_host(),
            Said::Choice(_) if !self.adds() => {}
            Said::Choice(n) if settled => self.chosen = HOLDS.get(n).map(|(holds, _)| *holds),
            Said::Decline if self.adds() => self.said = Some(DriveCardAnswer::Closed),
            Said::Decline if settled => self.eject(),
            Said::Act if !self.adds() => self.said = Some(DriveCardAnswer::Closed),
            Said::Act if settled => self.add(),
            _ => {}
        }
    }

    fn part_at(&self, doc: Option<&dyn Document>, at: (f32, f32)) -> Option<Part> {
        let doc = &doc?.inner();
        [
            (".close", Part::Close),
            (".back", Part::Back),
            (".choose", Part::Act),
            (".eject", Part::Eject),
            (".change", Part::Change),
            ("#keeper-0", Part::Holds(0)),
            ("#keeper-1", Part::Holds(1)),
        ]
        .into_iter()
        .find_map(|(selector, part)| is_on(doc, selector, at).then_some(part))
    }

    /// The left button goes down.
    pub(crate) fn press(&mut self, doc: Option<&dyn Document>, at: (f32, f32), settled: bool) {
        let part = self.part_at(doc, at);
        self.pressed = part.filter(|part| settled || *part == Part::Close);
    }

    /// The left button comes up: it does something only where the press was on the same.
    pub(crate) fn release_at(&mut self, doc: Option<&dyn Document>, at: (f32, f32)) {
        let pressed = self.pressed.take();
        if pressed.is_none() || self.part_at(doc, at) != pressed {
            return;
        }
        self.changes += 1;
        self.form.focus_on(Focus::Nowhere);
        match pressed {
            Some(Part::Close) => self.said = Some(DriveCardAnswer::Closed),
            Some(Part::Back) => self.go_back(),
            Some(Part::Act) if self.adds() => self.add(),
            Some(Part::Act | Part::Eject) => self.eject(),
            Some(Part::Change) => self.change_host(),
            Some(Part::Holds(n)) => self.chosen = Some(HOLDS[n].0),
            None => {}
        }
    }

    /// Lay out `doc`, which was built from [`Self::html`].
    pub(crate) fn lay_out(&self, doc: &mut BaseDocument, now: f64) {
        let name = match &self.card {
            DriveCard::Shared { name, .. } => Some(name.expose()),
            _ => None,
        };
        Drive::fit_title(name, doc, now);
    }

    pub(crate) fn html(&self, theme: Theme, contrast: Contrast) -> String {
        let ring = |focus, class| {
            if self.form.focus() == focus {
                class
            } else {
                ""
            }
        };
        let shown = |name: &str| escaped(&drawn_name(name, CopiesAsked::NAME_CHARS));
        let not_there_yet = |name: &str| {
            format!(
                "<div class=\"unsent\">Some changes in {name} haven't reached your host yet. This \
                 computer keeps them until they do.</div>"
            )
        };
        match &self.card {
            DriveCard::Add {
                name,
                kept_by: host,
                keeps_unsent,
                after_recovery,
            } => {
                let name = shown(name.expose());
                let host = host.as_ref().map(|host| {
                    let host = shown(host);
                    format!("<div class=\"kept\">Hosted by {host}</div>")
                });
                let asks = after_recovery.then(|| {
                    format!("<div>Last step. How should this computer hold {name}?</div>")
                });
                let ways = HOLDS.iter().enumerate().map(|(n, (holds, says))| {
                    let at = self.form.focus() == Focus::Choice(n);
                    Drive::choice(n, says, "", self.chosen == Some(*holds), at)
                });
                let shut = self.chosen.is_none();
                let body = format!(
                    "<div class=\"note lifted{cancel}{choose}\" role=\"dialog\" \
                     aria-label=\"{name}\">\
                     <div><div class=\"heading\">{name}</div>{host}</div>{unsent}{asks}\
                     <div class=\"keepers\" role=\"radiogroup\" aria-label=\"{name}\">{ways}</div>\
                     <div class=\"acts\">\
                     <div class=\"act cancel close\" role=\"button\">{leaves}</div>\
                     <div class=\"act choose{off}\" role=\"button\" aria-disabled=\"{shut}\">Add</div>\
                     </div></div>",
                    cancel = ring(Focus::Decline, " on-cancel"),
                    choose = ring(Focus::Act, " on-choose"),
                    host = host.unwrap_or_default(),
                    asks = asks.unwrap_or_default(),
                    ways = ways.collect::<String>(),
                    unsent = if *keeps_unsent {
                        not_there_yet(&name)
                    } else {
                        String::new()
                    },
                    leaves = if *after_recovery { "Later" } else { "Cancel" },
                    off = if shut { " shut" } else { "" },
                );
                page(theme, contrast, &[CARD_STYLE, NAME_STYLE], &body)
            }
            DriveCard::Shared {
                name,
                kept_by: host,
                on_now,
                hold_off,
                holds,
                copies,
                can_eject,
                ..
            } => {
                let name = shown(name.expose());
                // A host with no name is reached, or is not with its connection off here, or the drive
                // can be ejected. Where it is none of those, no host is known here to keep the drive.
                let none = host.is_none() && !on_now && !hold_off && !can_eject;
                let (awake, reached) = match (on_now, hold_off) {
                    _ if none => ("", "None on this computer yet"),
                    (true, _) => (" awake", "On now"),
                    (false, true) => ("", "Connection off on this computer"),
                    (false, false) => ("", "Not reachable now"),
                };
                let dot = if none {
                    String::new()
                } else {
                    format!("<div class=\"dot{awake}\"></div>")
                };
                let host = host.as_ref().map(|host| format!("{} · ", shown(host)));
                let host = host.unwrap_or_default();
                let held = match holds {
                    // With no host there is none to open the rest from, and where no place holds all
                    // of it this computer does not.
                    _ if none && (*copies == 0 || *holds == DriveHolds::WhenNeeded) => {
                        "Only some of it is on this computer"
                    }
                    DriveHolds::All => "All of it is on this computer",
                    DriveHolds::WhenNeeded => "Opens when needed",
                };
                // One place holds all of it only where that is the host, which is this computer
                // where the drive cannot be ejected from it.
                let copies = match (copies, can_eject) {
                    (0, _) if none => String::new(),
                    (1, false) if none => "1 copy".to_owned(),
                    (1, false) => "1 copy, on this computer".to_owned(),
                    (1, true) => "1 copy".to_owned(),
                    (n, _) => format!("{n} copies"),
                };
                let copies = if copies.is_empty() {
                    copies
                } else {
                    format!("<div class=\"row\">{copies}</div>")
                };
                let row = |class, says, focus| {
                    format!(
                        "<div class=\"row {class}\" role=\"button\"><div class=\"line-of{}\">\
                         <div class=\"what\">{says}</div></div></div>",
                        ring(focus, " ring")
                    )
                };
                let acts = match (can_eject, self.asking) {
                    (_, false) => format!(
                        "<div class=\"box\">{}{}</div>",
                        row("change", "Change host", CHANGE),
                        if *can_eject {
                            row("eject", "Eject from this computer", Focus::Decline)
                        } else {
                            String::new()
                        },
                    ),
                    (_, true) => format!(
                        "<div class=\"box\"><div class=\"row\">{line}\
                         <div class=\"acts{back}{eject}\">\
                         <div class=\"act cancel back\" role=\"button\">Cancel</div>\
                         <div class=\"act choose\" role=\"button\">Eject</div></div></div></div>",
                        line = not_there_yet(&name),
                        back = ring(BACK, " on-cancel"),
                        eject = ring(Focus::Decline, " on-choose"),
                    ),
                };
                let body = format!(
                    "<div class=\"settings\" role=\"dialog\" aria-label=\"{name}\">\
                     <div class=\"top\"><div class=\"title\"><span>{name}</span></div>\
                     <div class=\"done close{done}\" role=\"button\">Done</div></div>\
                     <div class=\"box\"><div class=\"row\"><div class=\"line-of\"><div>Host</div>\
                     <div class=\"value reach\">{dot}\
                     <div class=\"host\">{host}{reached}</div></div></div></div>\
                     <div class=\"row\">{held}</div>{copies}</div>\
                     {acts}</div>",
                    done = ring(Focus::Act, " ring"),
                );
                let styles = [CARD_STYLE, SETTINGS_STYLE, NAME_STYLE, HOSTED_STYLE];
                page(theme, contrast, &styles, &body)
            }
            DriveCard::New { .. } | DriveCard::OneComputer { .. } => String::new(),
        }
    }
}

/// Whether the host is reached, and the rows that act.
const HOSTED_STYLE: &str = "
/* The host's name wraps where it is long. */
.reach { flex: 1; min-width: 0; justify-content: flex-end; display: flex; align-items: center; gap: var(--space-2); }
.host { min-width: 0; overflow-wrap: anywhere; }
.dot { flex: none; box-sizing: border-box; width: var(--space-2); height: var(--space-2);
  border: 1.5px solid var(--door-text-quiet); border-radius: var(--radius-full); }
.awake { border-color: var(--door-primary); background: var(--door-primary); }
.change, .eject { text-align: center; color: var(--door-primary); font-weight: var(--weight-semibold); }
.row .acts { margin-top: var(--space-3); }
";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drive::tests::{click, key, lay_out, rect, said, text, up, with};
    use crate::pick::Note;
    use kotton_wire::ipc::SecretText;

    const UNSENT: &str = "Some changes in Letters haven't reached your host yet. This computer \
                          keeps them until they do.";

    fn add(keeps_unsent: bool, after_recovery: bool) -> DriveCard {
        DriveCard::Add {
            name: SecretText::new("Letters"),
            kept_by: Some("Study".into()),
            keeps_unsent,
            after_recovery,
        }
    }

    fn shared(on_now: bool, can_eject: bool, unsent: bool) -> DriveCard {
        DriveCard::Shared {
            name: SecretText::new("Letters"),
            kept_by: Some("Study".into()),
            on_now,
            hold_off: false,
            holds: DriveHolds::All,
            copies: 2,
            can_eject,
            unsent,
        }
    }

    fn all(note: &Note) -> String {
        said(note, "[role=dialog]").concat()
    }

    fn count(note: &Note, selector: &str) -> usize {
        with(note, selector, |_| ()).len()
    }

    /// The bytes the daemon is told, where it is told something.
    fn told(note: &mut Note) -> Option<String> {
        let answer = note.drive_said()?;
        Some(serde_json::to_string(&answer).unwrap())
    }

    fn tab(note: &mut Note) {
        key(note, PromptKey::Tab { back: false });
    }

    /// **Nothing is chosen beforehand, and Add sends nothing until something is.**
    #[test]
    fn a_drive_is_added_as_it_was_chosen_and_not_before() {
        for (n, sends) in [r#"{"Add":"All"}"#, r#"{"Add":"WhenNeeded"}"#]
            .into_iter()
            .enumerate()
        {
            let mut note = up(add(false, false));
            assert_eq!(
                all(&note),
                "LettersHosted by StudyKeep all of itOpen when neededCancelAdd"
            );
            assert!(!note.takes_text());
            assert_eq!((count(&note, ".chosen"), count(&note, ".shut")), (0, 1));
            click(&mut note, ".choose");
            assert_eq!(told(&mut note), None, "nothing is chosen");
            assert_eq!(count(&note, "#keeper-0.at"), 1, "it is asked for");
            click(&mut note, &format!("#keeper-{n}"));
            assert_eq!(count(&note, ".chosen"), 1);
            assert_eq!(count(&note, &format!("#keeper-{n}.chosen")), 1);
            assert_eq!(count(&note, ".shut"), 0);
            assert_eq!(told(&mut note), None, "a choice is not the act");
            click(&mut note, ".choose");
            assert_eq!(told(&mut note).as_deref(), Some(sends));
        }
    }

    #[test]
    fn a_drive_is_added_with_the_keyboard() {
        let mut note = up(add(false, false));
        for _ in 0..4 {
            tab(&mut note);
        }
        assert_eq!(count(&note, ".on-choose"), 1);
        key(&mut note, PromptKey::Enter);
        assert_eq!(told(&mut note), None, "nothing is chosen");
        tab(&mut note);
        note.typed(&PromptKey::Enter, None, true, 9.0);
        lay_out(&mut note, Theme::Light);
        assert_eq!(count(&note, ".chosen"), 0, "it is held down");
        text(&mut note, " ");
        assert_eq!(said(&note, ".chosen"), ["Open when needed"]);
        tab(&mut note);
        assert_eq!(count(&note, ".on-cancel"), 1);
        tab(&mut note);
        key(&mut note, PromptKey::Enter);
        assert_eq!(told(&mut note).as_deref(), Some(r#"{"Add":"WhenNeeded"}"#));
    }

    /// **After a recovery one press brings all of it back.**
    #[test]
    fn after_a_recovery_keeping_all_of_it_is_marked() {
        let mut note = up(add(false, true));
        assert_eq!(
            all(&note),
            "LettersHosted by StudyLast step. How should this computer hold Letters?\
             Keep all of itOpen when neededLaterAdd"
        );
        assert_eq!(said(&note, ".chosen"), ["Keep all of it"]);
        click(&mut note, ".choose");
        assert_eq!(told(&mut note).as_deref(), Some(r#"{"Add":"All"}"#));
    }

    #[test]
    fn what_is_kept_unsent_is_said_on_the_card_that_adds() {
        let note = up(add(true, false));
        assert_eq!(said(&note, ".unsent"), [UNSENT]);
        assert!(rect(&note, ".kept").3 <= rect(&note, ".unsent").1);
        assert!(rect(&note, ".unsent").3 <= rect(&note, ".keepers").1);
    }

    /// A host this computer has no name for is not named, and neither card has a line for it.
    #[test]
    fn a_host_with_no_name_is_not_named() {
        let (mut adds, mut shows) = (add(false, false), shared(true, true, false));
        for card in [&mut adds, &mut shows] {
            if let DriveCard::Add { kept_by, .. } | DriveCard::Shared { kept_by, .. } = card {
                *kept_by = None;
            }
        }
        let says = "LettersKeep all of itOpen when neededCancelAdd";
        assert_eq!(all(&up(adds)), says);
        let says =
            "LettersDoneHostOn nowAll of it is on this computer2 copiesChange hostEject from this computer";
        assert_eq!(all(&up(shows)), says);
    }

    #[test]
    fn a_shared_drive_says_who_keeps_it_and_how_it_is_held() {
        let says = |card| all(&up(card));
        assert_eq!(
            says(shared(true, true, true)),
            "LettersDoneHostStudy · On nowAll of it is on this computer2 copiesChange hostEject from this computer",
            "what is unsent is said when Eject is pressed"
        );
        let mut away = shared(false, true, false);
        if let DriveCard::Shared { holds, copies, .. } = &mut away {
            (*holds, *copies) = (DriveHolds::WhenNeeded, 1);
        }
        assert_eq!(
            says(away),
            "LettersDoneHostStudy · Not reachable nowOpens when needed1 copyChange hostEject from this computer"
        );
        let mut off = shared(false, true, false);
        if let DriveCard::Shared { hold_off, .. } = &mut off {
            *hold_off = true;
        }
        let off = up(off);
        assert_eq!(
            all(&off),
            "LettersDoneHostStudy · Connection off on this computerAll of it is on this computer\
             2 copiesChange hostEject from this computer"
        );
        assert_eq!((count(&off, ".dot"), count(&off, ".awake")), (1, 0));
        // The computer whose host keeps it.
        let mut here = shared(true, false, false);
        if let DriveCard::Shared { copies, .. } = &mut here {
            *copies = 1;
        }
        assert_eq!(
            says(here),
            "LettersDoneHostStudy · On nowAll of it is on this computer1 copy, on this computerChange host"
        );
    }

    /// **There is no Eject where the daemon says there is none**, by the pointer or the keyboard.
    #[test]
    fn a_drive_that_cannot_be_ejected_has_no_eject() {
        let mut note = up(shared(true, false, true));
        assert_eq!(count(&note, ".eject"), 0);
        for _ in 0..3 {
            tab(&mut note);
            assert_eq!(count(&note, ".change .ring"), 1);
            tab(&mut note);
            assert_eq!(
                count(&note, ".done.ring"),
                1,
                "Change host and Done are all there is"
            );
        }
        key(&mut note, PromptKey::Enter);
        assert_eq!(told(&mut note).as_deref(), Some(r#""Closed""#));
    }

    #[test]
    fn eject_answers_at_once_where_everything_was_sent() {
        let mut note = up(shared(true, true, false));
        click(&mut note, ".eject");
        assert_eq!(told(&mut note).as_deref(), Some(r#""Eject""#));

        let mut note = up(shared(false, true, false));
        tab(&mut note);
        tab(&mut note);
        assert_eq!(count(&note, ".eject .ring"), 1);
        key(&mut note, PromptKey::Enter);
        assert_eq!(told(&mut note).as_deref(), Some(r#""Eject""#));
    }

    /// **Every computer that has the drive can give it another host**: one that its host keeps it on,
    /// one whose own host keeps it, one that does not reach the host, and one where no host is known to.
    #[test]
    fn a_hosted_drive_offers_change_host_on_every_computer() {
        for card in [
            shared(true, true, false),
            shared(true, false, false),
            shared(false, true, true),
            no_host(1),
        ] {
            let mut note = up(card.clone());
            assert_eq!(said(&note, ".change"), ["Change host"]);
            click(&mut note, ".change");
            assert_eq!(told(&mut note).as_deref(), Some(r#""ChangeHost""#));

            let mut note = up(card);
            tab(&mut note);
            assert_eq!(count(&note, ".change .ring"), 1);
            note.typed(&PromptKey::Enter, None, true, 9.0);
            assert_eq!(told(&mut note), None, "it is held down");
            key(&mut note, PromptKey::Enter);
            assert_eq!(told(&mut note).as_deref(), Some(r#""ChangeHost""#));
        }
        // It is not beside the Eject that asks first.
        let mut note = up(shared(true, true, true));
        click(&mut note, ".eject");
        assert_eq!(count(&note, ".change"), 0);
        // A drive that is not on this computer yet has nothing to change.
        assert_eq!(count(&up(add(false, false)), ".change"), 0);
    }

    /// As the daemon says a drive that no host is known here to keep.
    fn no_host(copies: u32) -> DriveCard {
        let mut card = shared(false, false, true);
        if let DriveCard::Shared {
            kept_by, copies: n, ..
        } = &mut card
        {
            (*kept_by, *n) = (None, copies);
        }
        card
    }

    /// **A drive no host is known here to keep still has its card**, which says so, offers Change host
    /// and ejects nothing.
    #[test]
    fn a_drive_no_host_keeps_here_says_so_and_offers_change_host() {
        let (all_of_it, some) = (
            "All of it is on this computer",
            "Only some of it is on this computer",
        );
        for (holds, copies, says) in [
            (DriveHolds::All, 0, some.to_owned()),
            (DriveHolds::All, 1, format!("{all_of_it}1 copy")),
            (DriveHolds::All, 2, format!("{all_of_it}2 copies")),
            (DriveHolds::WhenNeeded, 0, some.to_owned()),
            (DriveHolds::WhenNeeded, 1, format!("{some}1 copy")),
        ] {
            let mut card = no_host(copies);
            if let DriveCard::Shared { holds: held, .. } = &mut card {
                *held = holds;
            }
            let note = up(card);
            assert_eq!(
                all(&note),
                format!("LettersDoneHostNone on this computer yet{says}Change host")
            );
            assert_eq!((count(&note, ".eject"), count(&note, ".dot")), (0, 0));
        }
        // One whose connection is off here is not that.
        let mut off = no_host(1);
        if let DriveCard::Shared { hold_off, .. } = &mut off {
            *hold_off = true;
        }
        assert_eq!(
            said(&up(off), ".value"),
            ["Connection off on this computer"]
        );
    }

    /// **Where something was not sent, Eject says so first**, and the second press ejects once what it
    /// says has been shown for as long as a card is before it acts.
    #[test]
    fn eject_says_first_what_has_not_reached_the_host() {
        let mut note = up(shared(false, true, true));
        let asks = |note: &mut Note| {
            click(note, ".eject");
            assert_eq!(told(note), None);
            assert_eq!(said(note, ".unsent"), [UNSENT]);
            assert_eq!(said(note, ".act"), ["Cancel", "Eject"]);
            assert_eq!(count(note, ".on-cancel"), 1, "the keyboard is on Cancel");
        };
        asks(&mut note);
        note.seen(8.9);
        click(&mut note, ".choose");
        key(&mut note, PromptKey::Enter);
        assert_eq!(told(&mut note), None, "it was shown just now");
        assert_eq!(count(&note, ".unsent"), 1);

        for goes_back in [
            |note: &mut Note| key(note, PromptKey::Escape),
            |note: &mut Note| click(note, ".back"),
            |note: &mut Note| key(note, PromptKey::Enter),
        ] {
            let mut note = up(shared(false, true, true));
            asks(&mut note);
            note.seen(0.0);
            goes_back(&mut note);
            assert_eq!(told(&mut note), None);
            assert_eq!((count(&note, ".unsent"), count(&note, ".eject")), (0, 1));
            asks(&mut note);
            note.seen(0.0);
            click(&mut note, ".choose");
            assert_eq!(told(&mut note).as_deref(), Some(r#""Eject""#));
        }

        // By the keyboard: from Cancel on to Eject.
        let mut note = up(shared(false, true, true));
        asks(&mut note);
        note.seen(0.0);
        tab(&mut note);
        assert_eq!(count(&note, ".on-choose"), 1);
        text(&mut note, " ");
        assert_eq!(told(&mut note).as_deref(), Some(r#""Eject""#));
    }

    /// **Closing either sends `Closed`**, and need not wait for the card to settle.
    #[test]
    fn closing_a_card_sends_closed_and_nothing_else() {
        for card in [add(true, true), shared(true, true, true)] {
            for closes in [
                |note: &mut Note| click(note, ".close"),
                |note: &mut Note| key(note, PromptKey::Escape),
            ] {
                let mut note = Note::drive(card.clone());
                lay_out(&mut note, Theme::Light);
                closes(&mut note);
                assert_eq!(told(&mut note).as_deref(), Some(r#""Closed""#));
                assert_eq!(told(&mut note), None);
            }
        }
    }

    /// Nothing but what closes a card acts before it has settled.
    #[test]
    fn a_card_that_was_just_shown_adds_and_ejects_nothing() {
        for (card, selector) in [
            (add(false, true), ".choose"),
            (shared(true, true, false), ".eject"),
            (shared(true, true, false), ".change"),
        ] {
            let mut note = Note::drive(card);
            lay_out(&mut note, Theme::Light);
            note.seen(8.9);
            click(&mut note, selector);
            key(&mut note, PromptKey::Tab { back: false });
            key(&mut note, PromptKey::Enter);
            assert_eq!(told(&mut note), None);
        }
    }

    /// The daemon says it again: what was chosen stays, and a card is not made into the other.
    #[test]
    fn what_the_daemon_says_from_now_is_drawn() {
        let mut note = up(add(false, false));
        click(&mut note, "#keeper-1");
        note.drive_is_now(shared(true, true, false));
        note.drive_is_now(add(true, false));
        lay_out(&mut note, Theme::Light);
        assert_eq!(said(&note, ".unsent"), [UNSENT]);
        assert_eq!(said(&note, ".chosen"), ["Open when needed"]);

        let mut note = up(shared(true, true, false));
        note.drive_is_now(shared(false, false, false));
        lay_out(&mut note, Theme::Light);
        assert_eq!(said(&note, ".value"), ["Study · Not reachable now"]);
        assert_eq!(count(&note, ".eject"), 0);
    }

    /// A long name is cut in the title and wraps elsewhere, and what is typed in one is not markup.
    #[test]
    fn a_long_name_stays_on_the_card() {
        let long = format!("<b>{}", "Letters&".repeat(30));
        let mut cards = [add(true, true), shared(false, true, true)];
        for card in &mut cards {
            if let DriveCard::Add { name, kept_by, .. } | DriveCard::Shared { name, kept_by, .. } =
                card
            {
                (*name, *kept_by) = (SecretText::new(&long), Some(long.clone()));
            }
        }
        for card in cards {
            let mut note = up(card);
            if count(&note, ".eject") == 1 {
                assert!(said(&note, ".title")[0].ends_with('…'));
                click(&mut note, ".eject");
            }
            assert_eq!(count(&note, "b"), 0);
            let on = rect(&note, "[role=dialog]");
            for inside in [".title", ".heading", ".host", ".value", ".unsent", ".acts"] {
                for (x0, x1) in with(&note, inside, |node| {
                    let x = node.absolute_position(0.0, 0.0).x;
                    (x, x + node.final_layout().size.width)
                }) {
                    assert!(on.0 <= x0 && x1 <= on.2, "{inside} is off the card");
                }
            }
        }
    }

    /// The style names no colour of its own.
    #[test]
    fn every_colour_is_a_token() {
        assert!(!HOSTED_STYLE.contains('#') && !HOSTED_STYLE.contains("rgb"));
    }
}
