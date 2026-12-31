// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The computer's own file dialogs**: which one the daemon asked for, what it says, and what the
//! person picked, as the daemon is told it.
//!
//! What was picked goes to the daemon and nowhere else. This module reads none of it and logs
//! nothing, and `scripts/hygiene.sh` holds that it names no call that would.
//!
//! The title is read by the computer's own dialog, which on Linux is another program, so it says
//! how many files and not which. Which ones is on [`Note`], in Kotton's own window. The card that
//! asks before a file is opened in another program is a [`Note`] too; starting the program is
//! `outside.rs`'s. So are the cards about a drive, and what is on those is `drive.rs`'s and
//! `hosted.rs`'s, and the card that asks before the window closes.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use kotton_wire::ipc::SecretText;
use kotton_wire::kuid_ipc::{
    ClosingWhy, CompositorEvent, ComputerPick, CopiesAsked, DriveCard, DriveCardAnswer,
};
use unicode_segmentation::UnicodeSegmentation;

use crate::drive::Drive;
use crate::field::{Held, PromptKey};
use crate::hosted::Hosted;
use crate::{escaped, Contrast, SurfaceBuffer, Theme, TOKENS_CSS};

/// The most picks one answer carries (`CompositorEvent::Picked`).
const MOST: usize = 4096;

/// What a dialog ended with: the picks, none where the person closed it, or `None` where the
/// computer could not show one.
pub(crate) type Answer = Pin<Box<dyn Future<Output = Option<Vec<PathBuf>>> + Send>>;

/// Where dialogs come from: the computer's ([`Computer`]), or a test's script.
pub(crate) trait Dialogs {
    /// Open the dialog for `pick`, over `window`. Called on the main thread, and it does not
    /// wait: the answer is awaited on another. `None` where there is no window to be over.
    fn open(
        &self,
        pick: ComputerPick,
        title: &str,
        window: Option<&dyn winit::window::Window>,
    ) -> Option<Answer>;
}

/// The dialogs and the computer's programs, and the runtime their answers are awaited on.
pub(crate) struct Picker {
    pub(crate) dialogs: Box<dyn Dialogs>,
    pub(crate) programs: Box<dyn crate::outside::Programs>,
    pub(crate) runtime: tokio::runtime::Handle,
}

/// The computer's own dialogs.
pub(crate) struct Computer;

impl Dialogs for Computer {
    fn open(
        &self,
        pick: ComputerPick,
        title: &str,
        window: Option<&dyn winit::window::Window>,
    ) -> Option<Answer> {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(title)
            .set_parent(window?);
        Some(match pick {
            ComputerPick::Files => {
                let picked = dialog.pick_files();
                Box::pin(async move {
                    match picked.await {
                        Some(files) => Some(files.into_iter().map(PathBuf::from).collect()),
                        // On Linux a dialog that was closed is an empty list, and this is one
                        // that no program there could show. Elsewhere this is a closed one.
                        None if cfg!(all(unix, not(target_os = "macos"))) => None,
                        None => Some(Vec::new()),
                    }
                })
            }
            // One that was closed and one that could not be shown are the same answer here.
            ComputerPick::SaveInto => {
                let picked = dialog.pick_folder();
                Box::pin(async move { Some(picked.await.map(PathBuf::from).into_iter().collect()) })
            }
        })
    }
}

/// What the dialog is called. It names no file.
pub(crate) fn title(pick: ComputerPick, saving: Option<&CopiesAsked>) -> Option<String> {
    match (pick, saving) {
        (ComputerPick::Files, _) => Some("Import into Kotton".to_owned()),
        (ComputerPick::SaveInto, Some(CopiesAsked { count: 1, .. })) => {
            Some("Save a copy of 1 file outside Kotton".to_owned())
        }
        (ComputerPick::SaveInto, Some(CopiesAsked { count, .. })) => {
            Some(format!("Save copies of {count} files outside Kotton"))
        }
        // Nothing to tell the person of, so nothing is asked of them.
        (ComputerPick::SaveInto, None) => None,
    }
}

/// What the daemon is told of a dialog. Only this module can name a path in it.
pub(crate) struct Picked {
    shown: bool,
    paths: Vec<String>,
    dropped: u32,
}

/// The paths are counted and not printed.
impl std::fmt::Debug for Picked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picked")
            .field("shown", &self.shown)
            .field("paths", &self.paths.len())
            .field("dropped", &self.dropped)
            .finish()
    }
}

impl Picked {
    /// No dialog was shown.
    pub(crate) const NOT_SHOWN: Self = Self {
        shown: false,
        paths: Vec::new(),
        dropped: 0,
    };

    /// What `answer` says. A pick that is not Unicode, one that is not a whole path and those past
    /// the first [`MOST`] are counted and left out.
    pub(crate) fn of(answer: Option<Vec<PathBuf>>) -> Self {
        let Some(picks) = answer else {
            return Self::NOT_SHOWN;
        };
        let all = picks.len();
        let paths: Vec<String> = picks
            .into_iter()
            .filter(|path| path.is_absolute())
            .filter_map(|path| path.into_os_string().into_string().ok())
            .take(MOST)
            .collect();
        Self {
            shown: true,
            dropped: (all - paths.len()) as u32,
            paths,
        }
    }

    /// The event that tells the daemon, for dialog `id`.
    pub(crate) fn told(self, id: u64) -> CompositorEvent {
        CompositorEvent::Picked {
            id,
            shown: self.shown,
            paths: self.paths,
            dropped: self.dropped,
        }
    }
}

/// The dialog that is open, or the card that is up.
pub(crate) struct Picking {
    pub(crate) id: u64,
    /// The surface it was asked for.
    pub(crate) handle: kotton_wire::SurfaceHandle,
    /// The card, where there is one: what copies are being saved of, what is to be opened in
    /// another program, or a drive.
    pub(crate) note: Option<Note>,
}

/// How long the card is in front of a person before its buttons act, in seconds. A press or a key
/// meant for what was there before is not an answer to it.
const SETTLES: f64 = 0.5;

/// The most characters of a name that are drawn.
const DRAWN_CHARS: usize = 512;

/// A name as the card draws it. A character that draws nothing or turns the text around it is
/// `\u{fffd}`, so that a name reads as it is written and stays on its own line. The daemon marks
/// these and more before a name is sent ([`kotton_wire::kuid_ipc::shown_name`]). One of more than
/// `most` code points ends in `…` and its extension, and is cut between two characters.
pub(crate) fn drawn_name(name: &str, most: usize) -> String {
    let turns = |c: char| {
        c.is_control()
            || matches!(c, '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let drawn: String = name
        .chars()
        .map(|c| if turns(c) { '\u{fffd}' } else { c })
        .collect();
    if drawn.chars().count() <= most {
        return drawn;
    }
    let (start, end) = extension(&drawn);
    let mut room = most - 1 - end.chars().count();
    let kept = start.graphemes(true).take_while(|letter| {
        let left = room.checked_sub(letter.chars().count());
        room = left.unwrap_or(0);
        left.is_some()
    });
    format!("{}…{end}", kept.collect::<String>())
}

/// `name` in two: what is cut where there is no room for it, and its last dot with what follows,
/// which is empty where that is too long to be an extension.
pub(crate) fn extension(name: &str) -> (&str, &str) {
    let dot = name.rfind('.');
    let dot = dot.filter(|dot| *dot > 0 && name[*dot..].chars().count() <= 16);
    name.split_at(dot.unwrap_or(name.len()))
}

/// The most characters of an app's name that are drawn. It is in a title, which does not scroll,
/// beside a file's name.
const APP_CHARS: usize = 64;

/// The title of every card an app asks for: the app called `asker` wants to `verb` (in small
/// letters) `what`. Where `kuid` has no name for the app, it is what would be done, with no app.
fn title_of(asker: &str, verb: &str, what: &str) -> String {
    let app = drawn_name(asker.trim(), APP_CHARS);
    if app.is_empty() {
        let (first, rest) = verb.split_at(1);
        return format!("{}{rest} {what}", first.to_uppercase());
    }
    format!("{app} wants to {verb} {what}")
}

/// What a person can ask of the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Do what the card asks about ([`Next`]).
    Choose,
    /// Do nothing.
    Cancel,
}

/// What a card asks about, and so what is done once the person says yes. A title is not
/// printed.
pub(crate) enum Next {
    /// Open the computer's dialog that picks a folder, called this.
    Dialog(String),
    /// Tell the daemon that the file may be opened in another program.
    Program,
    /// Close the window.
    Close,
}

/// What a card is about, as it says it.
enum About {
    Copies {
        count: u32,
        named: usize,
        /// The names as the document has them, written once: there can be a thousand.
        rows: String,
    },
    /// A file to open in another program.
    Outside,
    /// A drive, to make or to show. What is asked on it and answered is all its own.
    Drive(Box<Drive>),
    /// A drive a host keeps, to add on this computer or to show.
    Hosted(Box<Hosted>),
    /// Closing the window, and what ends with it.
    Closing(ClosingWhy),
}

/// Whether `(x, y)` of `doc` is in what `selector` finds.
pub(crate) fn is_on(doc: &blitz_dom::BaseDocument, selector: &str, (x, y): (f32, f32)) -> bool {
    let found = doc.query_selector(selector).ok().flatten();
    found.and_then(|id| doc.get_node(id)).is_some_and(|node| {
        let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
        (at.x..at.x + size.width).contains(&x) && (at.y..at.y + size.height).contains(&y)
    })
}

/// **What leaves Kotton, asked in its own window**: the files copies are saved of, or the file to
/// open in another program.
///
/// **What is being copied out is said in Kotton's own window before the dialog opens and until it
/// ends**: a card in the middle of the window, over everything in it, headed by the app that asks and
/// what it wants, with every name the daemon gave, in its order. The names scroll where they do not
/// fit. The dialog opens by a button on the card, so every name can be
/// reached first, also where the dialog keeps input from the window under it. `kuid` draws the
/// card, and no app can.
pub(crate) struct Note {
    /// The app that asked, by the name `kuid` has for it, and what it wants ([`title_of`]).
    heading: String,
    about: About,
    pub(crate) doc: Option<Box<dyn blitz_dom::Document>>,
    /// What the document was built in and, of a card about a drive, its [`Drive::revision`]; and the
    /// size and scale it is laid out at.
    built: Option<(Theme, Contrast, u64)>,
    laid: Option<((u32, u32), f32)>,
    /// What it asks about, until the person says yes.
    asks: Option<Next>,
    /// The button the keyboard is on.
    focus: Option<Act>,
    /// The button the left button of the pointer went down on, while it is down.
    pressed: Option<Act>,
    /// When it was first in a frame that was shown with nothing over it.
    shown: Option<f64>,
    pub(crate) raster: SurfaceBuffer,
}

impl Note {
    /// A card that asks about `saving` for the app called `asker`, before a dialog called `title`.
    pub(crate) fn new(saving: CopiesAsked, title: String, asker: &str) -> Self {
        let mut rows = String::new();
        for name in &saving.names {
            rows.push_str("<div class=\"name\" role=\"listitem\">");
            rows.push_str(&escaped(&drawn_name(name, DRAWN_CHARS)));
            rows.push_str("</div>");
        }
        let what = match (saving.count, &saving.names[..]) {
            (1, [name]) => format!("“{}”", drawn_name(name, CopiesAsked::NAME_CHARS)),
            (1, _) => "1 file".to_owned(),
            (count, _) => format!("{count} files"),
        };
        let heading = title_of(asker, "save", &format!("{what} to this computer"));
        let about = About::Copies {
            count: saving.count,
            named: saving.names.len(),
            rows,
        };
        Self::about(about, Some(Next::Dialog(title)), heading)
    }

    /// A card that asks whether to open the file `name` in another program, for the app called
    /// `asker`.
    pub(crate) fn outside(name: &SecretText, asker: &str) -> Self {
        // The heading does not scroll, so the name is no longer than the daemon gives one, and the
        // buttons stay in the smallest window.
        let name = drawn_name(name.expose(), CopiesAsked::NAME_CHARS);
        let heading = title_of(asker, "open", &format!("“{name}” externally"));
        Self::about(About::Outside, Some(Next::Program), heading)
    }

    /// A card about a drive. It names no app: nothing of the person's goes to the one that asked.
    pub(crate) fn drive(card: DriveCard) -> Self {
        let about = match Hosted::of(&card) {
            Some(hosted) => About::Hosted(Box::new(hosted)),
            None => About::Drive(Box::new(Drive::new(card))),
        };
        Self::about(about, None, String::new())
    }

    /// A card that asks before the window closes. No app asks for it, and the keyboard is on the
    /// button that keeps the window open.
    pub(crate) fn closing(why: ClosingWhy) -> Self {
        let heading = "Close Kotton?".to_owned();
        let mut note = Self::about(About::Closing(why), Some(Next::Close), heading);
        note.focus = Some(Act::Cancel);
        note
    }

    fn about(about: About, asks: Option<Next>, heading: String) -> Self {
        Self {
            heading,
            about,
            doc: None,
            built: None,
            laid: None,
            asks,
            focus: None,
            pressed: None,
            shown: None,
            raster: SurfaceBuffer::new(),
        }
    }

    /// The card about a drive, if it is one.
    fn as_drive(&self) -> Option<&Drive> {
        match &self.about {
            About::Drive(drive) => Some(drive),
            _ => None,
        }
    }

    /// The same with its document, once it has been laid out.
    fn as_drive_mut(&mut self) -> Option<(&mut Drive, Option<&dyn blitz_dom::Document>)> {
        match &mut self.about {
            About::Drive(drive) => Some((drive, self.doc.as_deref())),
            _ => None,
        }
    }

    /// Whether it is about a drive.
    pub(crate) fn is_drive(&self) -> bool {
        matches!(self.about, About::Drive(_) | About::Hosted(_))
    }

    /// `does` something on the card about a drive a host keeps, if it is one. Whether it is. Where
    /// the card asks something new from then on, it settles again.
    fn on_hosted(
        &mut self,
        does: impl FnOnce(&mut Hosted, Option<&dyn blitz_dom::Document>),
    ) -> bool {
        let About::Hosted(hosted) = &mut self.about else {
            return false;
        };
        let asked = hosted.is_asking();
        does(hosted, self.doc.as_deref());
        if hosted.is_asking() && !asked {
            self.shown = None;
        }
        true
    }

    /// Whether what is typed goes into a field on it.
    pub(crate) fn takes_text(&self) -> bool {
        self.as_drive().is_some_and(Drive::takes_text)
    }

    /// Where the caret is in its document, while what is typed goes into a field on it.
    pub(crate) fn caret(&self) -> Option<(f64, f64, f64, f64)> {
        self.as_drive()?.caret(&self.doc.as_ref()?.inner())
    }

    /// What the daemon says is on it from now, if it is about a drive.
    pub(crate) fn drive_is_now(&mut self, card: DriveCard) {
        if self.on_hosted(|hosted, _| hosted.now(&card)) {
            return;
        }
        if let Some((drive, _)) = self.as_drive_mut() {
            drive.now(card);
        }
    }

    /// What the person did on a card about a drive, since this was asked last.
    pub(crate) fn drive_said(&mut self) -> Option<DriveCardAnswer> {
        match &mut self.about {
            About::Drive(drive) => drive.said(),
            About::Hosted(hosted) => hosted.said(),
            _ => None,
        }
    }

    /// A key, or text from an input method, on a card about a drive. `pasted` is the clipboard's
    /// text where the key pastes.
    pub(crate) fn typed(&mut self, key: &PromptKey, pasted: Option<Held>, repeat: bool, now: f64) {
        let settled = self.settled(now);
        if self.on_hosted(|hosted, _| hosted.key(key, repeat, settled)) {
            return;
        }
        let Some((drive, _)) = self.as_drive_mut() else {
            return;
        };
        match (key, pasted) {
            (PromptKey::Paste, Some(text)) => drive.paste(text.as_str()),
            (PromptKey::Paste | PromptKey::Other, _) => {}
            _ => drive.key(key, repeat, settled),
        }
    }

    /// Lay it out, if it is not laid out so already. It is built once for a theme, and one about a
    /// drive again when what is on it changes: a new size lays out the same document, which stays
    /// where it was scrolled to.
    pub(crate) fn lay_out(
        &mut self,
        size: (u32, u32),
        scale: f32,
        theme: Theme,
        contrast: Contrast,
        now: f64,
    ) {
        let revision = match &self.about {
            About::Drive(drive) => drive.revision(),
            About::Hosted(hosted) => hosted.revision(),
            _ => 0,
        };
        let (built, laid) = (Some((theme, contrast, revision)), Some((size, scale)));
        if self.built == built && self.laid == laid {
            return;
        }
        match self.doc.as_mut().filter(|_| self.built == built) {
            Some(doc) => crate::resize_document(doc.as_mut(), size, scale),
            None => {
                let html = self.html(theme, contrast);
                self.doc = Some(crate::document_at(&html, size, scale));
            }
        }
        (self.built, self.laid) = (built, laid);
        self.say_what_shows(now);
        self.raster.invalidate();
    }

    /// What of it shows: the buttons while it asks, a ring on the one the keyboard is on, and the
    /// line that says there are more names than are in sight, which is there only when there are.
    /// That line takes room from the list, so a list that needs it goes on needing it.
    fn say_what_shows(&mut self, now: f64) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        let mut doc = doc.inner_mut();
        // What shows of a card about a drive is in its document as it is built, but for how much of
        // its name there is room for.
        if let About::Drive(drive) = &self.about {
            drive.lay_out(&mut doc, now);
            return;
        }
        if let About::Hosted(hosted) = &self.about {
            hosted.lay_out(&mut doc, now);
            return;
        }
        let mut class = "note".to_owned();
        if self.asks.is_some() {
            class.push_str(" asks");
        }
        if matches!(self.about, About::Closing(_)) {
            class.push_str(" closing");
        }
        class.push_str(match self.focus {
            Some(Act::Choose) => " on-choose",
            Some(Act::Cancel) => " on-cancel",
            None => "",
        });
        let scrolls = format!("{class} scrolls");
        for class in [&class, &scrolls] {
            let card = doc.query_selector(".note").ok().flatten();
            let Some(card) = card else {
                return;
            };
            let name =
                blitz_dom::QualName::new(None, blitz_dom::ns!(), blitz_dom::local_name!("class"));
            doc.mutate().set_attribute(card, name, class);
            doc.resolve(now);
            let list = doc.query_selector(".names").ok().flatten();
            let list = list.and_then(|list| doc.get_node(list));
            if list.is_none_or(|list| list.final_layout().scroll_height() <= 0.0) {
                return;
            }
        }
        drop(doc);
        self.say_how_many_are_below();
    }

    /// Put in the line under a list that scrolls how many names end below what is in sight.
    fn say_how_many_are_below(&mut self) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        let mut doc = doc.inner_mut();
        let list = doc.query_selector(".names").ok().flatten();
        let Some(list) = list.and_then(|list| doc.get_node(list)) else {
            return;
        };
        // Positions are whole pixels, and a scroll is not.
        let seen = list.scroll_offset().y + f64::from(list.final_layout().size.height) + 1.0;
        let ends = |row: &&blitz_dom::NodeId| {
            doc.get_node(**row).is_some_and(|row| {
                let layout = row.final_layout();
                f64::from(layout.location.y + layout.size.height) > seen
            })
        };
        let said = match list.children.iter().filter(ends).count() {
            0 => "Scroll to see every name.".to_owned(),
            below => format!("{below} more below. Scroll to see every name."),
        };
        let line = doc.query_selector(".scroll").ok().flatten();
        let words = line.and_then(|line| doc.get_node(line)?.children.first().copied());
        if let Some(words) = words {
            doc.mutate().set_node_text(words, &said);
        }
    }

    /// Whether `at` of its document is in what `selector` finds.
    fn is_on(&self, selector: &str, at: (f32, f32)) -> bool {
        let Some(doc) = self.doc.as_ref() else {
            return false;
        };
        is_on(&doc.inner(), selector, at)
    }

    /// The button a point is on, while the card asks.
    fn act_at(&self, at: (f32, f32)) -> Option<Act> {
        self.asks.as_ref()?;
        let on = |(selector, act)| self.is_on(selector, at).then_some(act);
        [(".choose", Act::Choose), (".cancel", Act::Cancel)]
            .into_iter()
            .find_map(on)
    }

    /// It was in a frame that was shown at `now`, with nothing over it.
    pub(crate) fn seen(&mut self, now: f64) {
        self.shown.get_or_insert(now);
    }

    /// Whether it has been in such a frame, since something was over it last.
    pub(crate) fn was_seen(&self) -> bool {
        self.shown.is_some()
    }

    /// Something is over it. What was pressed on it is let go of there, and it settles again.
    pub(crate) fn covered(&mut self) {
        self.pressed = None;
        self.shown = None;
        if let Some((drive, _)) = self.as_drive_mut() {
            drive.covered();
        }
        self.on_hosted(|hosted, _| hosted.covered());
    }

    /// Whether it has been there for long enough to be answered.
    fn settled(&self, now: f64) -> bool {
        self.shown.is_some_and(|shown| now - shown >= SETTLES)
    }

    /// The left button goes down. One that does before the card has settled presses nothing.
    pub(crate) fn press(&mut self, at: (f32, f32), now: f64) {
        let settled = self.settled(now);
        if self.on_hosted(|hosted, doc| hosted.press(doc, at, settled)) {
            return;
        }
        if let Some((drive, Some(doc))) = self.as_drive_mut() {
            drive.press(&doc.inner(), at, now, settled);
            return;
        }
        self.pressed = self.act_at(at).filter(|_| settled);
    }

    /// The left button comes up: it asks for a button only when the press was on it too. What it
    /// does on a card about a drive is [`Self::drive_said`]'s to say.
    pub(crate) fn release_at(&mut self, at: (f32, f32)) -> Option<Act> {
        if self.on_hosted(|hosted, doc| hosted.release_at(doc, at)) {
            return None;
        }
        if let Some((drive, Some(doc))) = self.as_drive_mut() {
            drive.release_at(&doc.inner(), at);
            return None;
        }
        let pressed = self.pressed.take()?;
        (self.act_at(at) == Some(pressed)).then_some(pressed)
    }

    /// The person said yes: what is to be done, once. The card has no buttons from then on.
    pub(crate) fn chosen(&mut self) -> Option<Next> {
        self.focus = None;
        self.laid = None;
        self.asks.take()
    }

    #[cfg(test)]
    pub(crate) fn heading(&self) -> &str {
        &self.heading
    }

    /// Whether it waits for one of its buttons, and no dialog is open yet. One about a drive does
    /// for as long as it is up.
    pub(crate) fn asks(&self) -> bool {
        self.asks.is_some() || self.is_drive()
    }

    /// Whether it is about a file to open in another program.
    pub(crate) fn is_outside(&self) -> bool {
        matches!(self.about, About::Outside)
    }

    /// Take a wheel step at `at` of its document, which scrolls the names when that is on the card.
    pub(crate) fn wheel(&mut self, at: (f32, f32), (dx, dy): (f64, f64)) {
        if !self.is_on(".note", at) {
            return;
        }
        if let Some(doc) = self.doc.as_mut() {
            crate::wheel_into_layer(doc.as_mut(), at.0, at.1, dx, dy);
            self.raster.invalidate();
            self.say_how_many_are_below();
        }
    }

    /// A key goes down. Escape cancels. Tab goes to a button and on to the other, and Space
    /// presses the one it is on once the card has settled. Enter does nothing: one typed for the app as the card came must
    /// not open the dialog. Before the window closes it is as Space is, since it begins on the
    /// button that closes nothing. The keys that scroll a page scroll the names.
    pub(crate) fn key(
        &mut self,
        key: &winit::keyboard::Key,
        repeat: bool,
        now: f64,
    ) -> Option<Act> {
        use winit::keyboard::{Key, NamedKey};
        let settled = self.settled(now);
        let enters = matches!(self.about, About::Closing(_));
        // Nothing is asked of a card that has not been drawn.
        let doc = self.doc.as_mut()?;
        if self.asks.is_some() {
            match key {
                Key::Named(NamedKey::Escape) => return Some(Act::Cancel),
                Key::Named(NamedKey::Tab) => {
                    self.focus = Some(match self.focus {
                        Some(Act::Cancel) => Act::Choose,
                        Some(Act::Choose) | None => Act::Cancel,
                    });
                    self.laid = None;
                    return None;
                }
                Key::Character(typed) if typed == " " => {
                    return self.focus.filter(|_| settled && !repeat)
                }
                Key::Named(NamedKey::Enter) if enters => {
                    return self.focus.filter(|_| settled && !repeat)
                }
                _ => {}
            }
        }
        let mut doc = doc.inner_mut();
        let list = doc.query_selector(".names").ok().flatten()?;
        let height = doc.get_node(list)?.final_layout().size.height;
        let (dx, dy) = crate::key_scroll_pixels(key, height.into())?;
        doc.scroll_node_by_has_changed(list, dx, dy, |_| {});
        drop(doc);
        self.raster.invalidate();
        self.say_how_many_are_below();
        None
    }

    /// Let go of its pixels, which belong to the window they were drawn in. It is drawn again.
    pub(crate) fn release(&mut self) {
        self.raster.release();
        self.built = None;
    }

    /// What it says where the names given are not as many as the files.
    fn unlisted(count: u32, named: usize) -> Option<String> {
        let count = count as usize;
        let is = |n: usize| if n == 1 { "is" } else { "are" };
        match count.checked_sub(named) {
            Some(0) => None,
            Some(_) if named == 0 => Some("No names were given.".to_owned()),
            Some(more) => Some(format!("and {more} more that {} not listed", is(more))),
            None => Some(format!(
                "{named} names were given for {count} {}.",
                if count == 1 { "file" } else { "files" }
            )),
        }
    }

    fn html(&self, theme: Theme, contrast: Contrast) -> String {
        let (body, cancel, choose) = match &self.about {
            About::Copies { count, named, rows } => {
                let unlisted = Self::unlisted(*count, *named).map_or(String::new(), |said| {
                    format!("<div class=\"unlisted\">{said}</div>")
                });
                let kept = if *count == 1 {
                    "It will be an ordinary file"
                } else {
                    "They will be ordinary files"
                };
                let body = format!(
                    "<div class=\"names\" role=\"list\">{rows}</div>{unlisted}\
                     <div class=\"scroll\">Scroll to see every name.</div>\
                     <div class=\"kept\">{kept} on this computer, outside Kotton.</div>"
                );
                (body, "Cancel", "Choose a folder…")
            }
            About::Outside => {
                let body = "<div class=\"kept\">Kotton doesn't have an app for this kind of file \
                            yet.</div>\
                            <div class=\"kept\">A readable copy stays on this computer until you're \
                            done or Kotton locks. A power cut, or a program using it, can keep it \
                            longer.</div>";
                (body.to_owned(), "Cancel", "Continue")
            }
            About::Closing(why) => {
                let stops = match why {
                    ClosingWhy::KeepsAHost => "Your host stops while Kotton is closed.",
                };
                let body = format!("<div class=\"kept\">{stops}</div>");
                (body, "Keep open", "Close anyway")
            }
            About::Drive(drive) => return drive.html(theme, contrast),
            About::Hosted(hosted) => return hosted.html(theme, contrast),
        };
        let heading = escaped(&self.heading);
        let body = format!(
            "<div class=\"note\" role=\"dialog\" aria-label=\"{heading}\">\
             <div class=\"heading\">{heading}</div>\
             {body}\
             <div class=\"acts\"><div class=\"act cancel\" role=\"button\">{cancel}</div>\
             <div class=\"act choose\" role=\"button\">{choose}</div></div>\
             </div>"
        );
        page(theme, contrast, &[CARD_STYLE], &body)
    }
}

/// How a card looks, and where on its page it is.
pub(crate) const CARD_STYLE: &str = "
html, body { margin: 0; padding: 0; height: 100%; background: transparent; }
body { box-sizing: border-box; padding: var(--space-3) var(--space-5);
  display: flex; flex-direction: column; align-items: center;
  justify-content: center; font-family: var(--font-ui); }
.note { box-sizing: border-box; width: 420px; max-width: 100%; min-height: 0; padding: var(--space-3) var(--space-4);
  display: flex; flex-direction: column; gap: var(--space-2);
  background: var(--door-card); border-radius: var(--radius-md);
  border: var(--border-hairline) solid var(--door-edge); color: var(--door-text);
  font-size: var(--text-footnote); line-height: var(--leading-footnote); }
.heading, .unlisted, .scroll, .kept, .acts { flex: none; }
.heading { font-size: var(--text-callout); font-weight: var(--weight-medium);
  white-space: pre-wrap; overflow-wrap: anywhere; }
.names { min-height: 0; overflow-y: auto; }
.name { padding: var(--space-1) 0; white-space: pre-wrap; overflow-wrap: anywhere;
  border-top: var(--border-hairline) solid var(--door-quiet); }
.scroll { display: none; }
.scrolls .scroll { display: block; }
.kept { color: var(--door-text-quiet); }
.acts { display: none; gap: var(--space-3); }
.asks .acts { display: flex; }
.act { flex: 1; display: flex; align-items: center; justify-content: center;
  min-height: var(--space-10); border-radius: var(--btn-radius);
  font-size: var(--text-callout); font-weight: var(--weight-medium); }
.choose { background: var(--door-primary); color: var(--door-primary-text); }
.cancel { background: var(--door-quiet); color: var(--door-quiet-text); }
.closing .cancel { background: var(--door-primary); color: var(--door-primary-text); }
.closing .choose { background: var(--door-quiet); color: var(--door-quiet-text); }
.on-choose .choose, .on-cancel .cancel { box-shadow: var(--door-focus); }
";

/// A card's page: `body`, in `styles`.
pub(crate) fn page(theme: Theme, contrast: Contrast, styles: &[&str], body: &str) -> String {
    format!(
        "<html data-theme=\"{theme}\" data-contrast=\"{contrast}\"><head><style>{TOKENS_CSS}\n\
         {styles}</style></head><body>{body}</body></html>",
        theme = theme.attr(),
        contrast = contrast.attr(),
        styles = styles.concat(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(count: u32, names: &[&str]) -> Note {
        let names = names.iter().map(|n| (*n).to_owned()).collect();
        Note::new(CopiesAsked { count, names }, "a title".to_owned(), "Files")
    }

    /// `n` names, each its own.
    fn names(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("Letter {i}.pdf")).collect()
    }

    fn all_of(n: usize) -> Note {
        let (count, names) = (n as u32, names(n));
        Note::new(CopiesAsked { count, names }, "a title".to_owned(), "Files")
    }

    const DESK: (f32, f32) = (1280.0, 700.0);

    /// Laid out over a desk this size.
    fn laid(mut note: Note) -> Note {
        let size = (DESK.0 as u32, DESK.1 as u32);
        note.lay_out(size, 1.0, Theme::Light, Contrast::Standard, 0.0);
        note
    }

    fn with<T>(note: &Note, selector: &str, read: impl Fn(&blitz_dom::Node) -> T) -> Vec<T> {
        let doc = note.doc.as_ref().unwrap().inner();
        let found = doc.query_selector_all(selector).unwrap();
        found
            .iter()
            .map(|id| read(doc.get_node(*id).unwrap()))
            .collect()
    }

    /// The top and the bottom of what `selector` finds, where it is laid out before any scroll.
    fn spans(note: &Note, selector: &str) -> Vec<(f32, f32)> {
        with(note, selector, |node| {
            let top = node.absolute_position(0.0, 0.0).y;
            (top, top + node.final_layout().size.height)
        })
    }

    fn scrolled(note: &Note) -> f64 {
        with(note, ".names", |list| list.scroll_offset().y)[0]
    }

    fn scrolls(note: &Note) -> bool {
        with(note, ".scroll", |line| {
            line.final_layout().size.height > 0.0
        })[0]
    }

    /// **Every name is on the card, in the order given**, under how many there are.
    #[test]
    fn every_name_is_listed_in_order() {
        for (n, heading) in [
            (1, "Files wants to save “Letter 1.pdf” to this computer"),
            (3, "Files wants to save 3 files to this computer"),
            (40, "Files wants to save 40 files to this computer"),
            (1024, "Files wants to save 1024 files to this computer"),
        ] {
            let note = laid(all_of(n));
            assert_eq!(with(&note, ".heading", |h| h.text_content()), [heading]);
            assert_eq!(with(&note, ".name", |name| name.text_content()), names(n));
            assert!(spans(&note, ".name")
                .windows(2)
                .all(|two| two[0].1 <= two[1].0 + 1.0));
            assert_eq!(with(&note, ".unlisted", |_| ()), []);
            assert_eq!(scrolls(&note), n >= 40, "{n} names");
        }
        // Not in the order of the alphabet, and one that is there twice is there twice.
        let note = laid(note(3, &["b.txt", "a.pdf", "b.txt"]));
        let listed = with(&note, ".name", |name| name.text_content());
        assert_eq!(listed, ["b.txt", "a.pdf", "b.txt"]);
    }

    /// **A card that was not given every name says so**, and how many it was not given.
    #[test]
    fn names_that_were_not_given_are_counted() {
        let three = ["a.pdf", "b.txt", "c.png"];
        for (count, names, said) in [
            (12, &three[..], "and 9 more that are not listed"),
            (4, &three[..], "and 1 more that is not listed"),
            (5, &[][..], "No names were given."),
            (2, &three[..], "3 names were given for 2 files."),
        ] {
            let note = laid(note(count, names));
            assert_eq!(with(&note, ".unlisted", |line| line.text_content()), [said]);
            assert_eq!(with(&note, ".name", |name| name.text_content()), names);
        }
    }

    #[test]
    fn the_note_says_that_copies_are_outside_and_shows_a_name_as_text() {
        let kept = |note: &Note| with(note, ".kept", |line| line.text_content()).remove(0);
        let one = laid(note(1, &["<b>a</b> &amp;  b"]));
        assert_eq!(
            kept(&one),
            "It will be an ordinary file on this computer, outside Kotton."
        );
        assert_eq!(
            with(&one, ".name", |n| n.text_content()),
            ["<b>a</b> &amp;  b"]
        );
        let three = laid(all_of(3));
        assert_eq!(
            kept(&three),
            "They will be ordinary files on this computer, outside Kotton."
        );
    }

    /// **The card that asks before the window closes says what stops, and nothing more**, and all
    /// of it is in the smallest window.
    #[test]
    fn the_closing_card_is_whole_in_the_smallest_window() {
        let (w, h) = crate::MIN_WINDOW;
        for theme in [Theme::Light, Theme::Dark] {
            let mut note = Note::closing(ClosingWhy::KeepsAHost);
            note.lay_out((w, h), 1.0, theme, Contrast::Standard, 0.0);
            assert_eq!(
                with(&note, ".note", |card| card.text_content()),
                ["Close Kotton?Your host stops while Kotton is closed.Keep openClose anyway"]
            );
            assert_eq!(with(&note, ".on-cancel .cancel", |_| ()).len(), 1);
            let card = spans(&note, ".note")[0];
            assert!(card.0 >= 0.0 && card.1 <= h as f32, "{card:?}");
            for button in spans(&note, ".act") {
                assert!(button.0 > card.0 && button.1 < card.1 && button.1 > button.0);
            }
        }
    }

    /// **The dialog's title has the count and no name**, however many names there are.
    #[test]
    fn no_name_is_in_the_title() {
        for n in [1, 3, 40, 1024] {
            let (count, names) = (n as u32, names(n));
            let asked = CopiesAsked { count, names };
            let title = title(ComputerPick::SaveInto, Some(&asked)).unwrap();
            assert!(title.contains(&n.to_string()), "{title}");
            assert!(
                !title.contains("Letter") && !title.contains(".pdf"),
                "{title}"
            );
        }
    }

    /// **The last of a list that does not fit can be reached**, by the wheel and by the keyboard,
    /// and the rest of the card stays in sight.
    #[test]
    fn a_long_list_scrolls_to_its_last_name() {
        use winit::keyboard::{Key, NamedKey};
        for n in [40, 1024] {
            let mut note = laid(all_of(n));
            let list = spans(&note, ".names")[0];
            let far = f64::from(spans(&note, ".name")[n - 1].1 - list.1);
            assert!(far > 0.0, "{n} names fit");
            assert!(spans(&note, ".kept")[0].1 < DESK.1);

            let on = (DESK.0 / 2.0, (list.0 + list.1) / 2.0);
            note.wheel((20.0, on.1), (0.0, -60.0));
            assert_eq!(scrolled(&note), 0.0, "beside the card");
            note.wheel(on, (0.0, -60.0));
            assert_eq!(scrolled(&note), 60.0);
            note.wheel(on, (0.0, -1e6));
            assert!(
                (scrolled(&note) - far).abs() < 1.5,
                "{} of {far}",
                scrolled(&note)
            );

            assert_eq!(note.key(&Key::Named(NamedKey::Home), false, 9.0), None);
            assert_eq!(scrolled(&note), 0.0);
            assert_eq!(note.key(&Key::Named(NamedKey::End), false, 9.0), None);
            assert!((scrolled(&note) - far).abs() < 1.5);
        }
    }

    /// **The line under a list that does not fit says how many names are below**, as it scrolls,
    /// and is not there when the list fits.
    #[test]
    fn the_scroll_line_counts_what_is_below() {
        let line = |note: &Note| with(note, ".scroll", |line| line.text_content()).remove(0);
        let mut note = laid(all_of(40));
        let list = spans(&note, ".names")[0];
        let rows = spans(&note, ".name");
        let below = rows.iter().filter(|row| row.1 > list.1 + 1.0).count();
        assert!((10..35).contains(&below), "{below}");
        let more = |n: usize| format!("{n} more below. Scroll to see every name.");
        assert_eq!(line(&note), more(below));
        let on = (DESK.0 / 2.0, (list.0 + list.1) / 2.0);
        let row = f64::from(rows[1].0 - rows[0].0);
        note.wheel(on, (0.0, -row * 5.0));
        assert_eq!(line(&note), more(below - 5));
        note.wheel(on, (0.0, -1e6));
        assert_eq!(line(&note), "Scroll to see every name.");
        note.lay_out((1280, 1600), 1.0, Theme::Light, Contrast::Standard, 0.0);
        assert!(!scrolls(&note), "there is room for all of them now");
        assert!(!scrolls(&laid(all_of(3))));
    }

    /// **The card is in the middle**, and inside the smallest window, and says who asks.
    #[test]
    fn the_card_is_in_the_middle_and_names_the_app() {
        for (n, (w, h)) in [(1, (1280, 700)), (40, (1280, 700)), (40, (520, 660))] {
            let mut note = all_of(n);
            note.lay_out((w, h), 1.0, Theme::Light, Contrast::Standard, 0.0);
            let (at, size) = with(&note, ".note", |card| {
                (card.absolute_position(0.0, 0.0), card.final_layout().size)
            })[0];
            let (right, foot) = (w as f32 - at.x - size.width, h as f32 - at.y - size.height);
            assert!(at.x > 0.0 && at.y > 0.0);
            assert!((at.x - right).abs() <= 1.0 && (at.y - foot).abs() <= 1.0);
            assert!(note.heading().starts_with("Files wants to save "));
        }
    }

    /// **A name is drawn as it is written, on lines of its own**: what would hide or turn text, or
    /// break the line, is a mark a person can see. One too long to draw keeps its extension.
    #[test]
    fn a_name_cannot_hide_or_turn_or_go_on_for_ever() {
        let odd = "a\u{202e}fdp.exe\nb\u{200b}\u{2066}\t\u{2028}\u{feff}.txt";
        let shown = "a\u{fffd}fdp.exe\u{fffd}b\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}.txt";
        let mut note = note(1, &[odd]);
        assert!(
            matches!(&note.about, About::Copies { rows, .. } if !rows.contains(['\u{202e}', '\n', '\u{2066}']))
        );
        note = laid(note);
        assert_eq!(with(&note, ".name", |name| name.text_content()), [shown]);

        let whole = format!("{}.pdf", "é".repeat(DRAWN_CHARS - 4));
        assert_eq!(drawn_name(&whole, DRAWN_CHARS), whole);
        let cut = drawn_name(&format!("{}.pdf", "é".repeat(5000)), DRAWN_CHARS);
        assert_eq!(cut, format!("{}….pdf", "é".repeat(DRAWN_CHARS - 5)));
        let bare = drawn_name(&format!("a.{}", "é".repeat(5000)), DRAWN_CHARS);
        assert_eq!(bare.chars().count(), DRAWN_CHARS);
        assert!(bare.ends_with("é…"));
        // A letter and its accent are cut together.
        let accents = drawn_name(&format!("a{}", "e\u{301}".repeat(5)), 9);
        assert_eq!(accents, format!("a{}…", "e\u{301}".repeat(3)));
        let real = CopiesAsked::of(&[format!("/{odd}")]).names.remove(0);
        assert_eq!(
            drawn_name(odd, DRAWN_CHARS),
            real,
            "the daemon's marks are these"
        );
    }

    /// **The buttons are there until the folder is asked for**, and each acts by a press and a
    /// release on it. The keyboard gets to them by Tab, and Enter opens nothing.
    #[test]
    fn the_card_asks_until_a_folder_is_asked_for() {
        use winit::keyboard::{Key, NamedKey};
        let middle = |note: &Note, selector: &str| {
            with(note, selector, |node| {
                let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
                (at.x + size.width / 2.0, at.y + size.height / 2.0)
            })[0]
        };
        for n in [1, 40] {
            let mut note = laid(all_of(n));
            note.seen(0.0);
            let words = with(&note, ".act", |act| act.text_content());
            assert_eq!(words, ["Cancel", "Choose a folder…"]);
            let (choose, cancel) = (middle(&note, ".choose"), middle(&note, ".cancel"));
            let heading = middle(&note, ".heading");
            for (down, up, act) in [
                (choose, choose, Some(Act::Choose)),
                (cancel, cancel, Some(Act::Cancel)),
                (choose, cancel, None),
                (heading, choose, None),
                (choose, (2.0, 2.0), None),
            ] {
                note.press(down, 9.0);
                assert_eq!(note.release_at(up), act);
            }
            assert_eq!(note.release_at(choose), None, "a release with no press");

            let space = Key::Character(" ".into());
            let (tab, enter) = (Key::Named(NamedKey::Tab), Key::Named(NamedKey::Enter));
            assert_eq!(
                note.key(&space, false, 9.0),
                None,
                "the keyboard is on no button"
            );
            for act in [Act::Cancel, Act::Choose, Act::Cancel, Act::Choose] {
                assert_eq!(note.key(&tab, false, 9.0), None);
                assert_eq!(note.key(&enter, false, 9.0), None);
                assert_eq!(note.key(&space, true, 9.0), None, "it is held down");
                assert_eq!(note.key(&space, false, 9.0), Some(act));
            }
            let escape = Key::Named(NamedKey::Escape);
            assert_eq!(note.key(&escape, false, 9.0), Some(Act::Cancel));

            assert!(matches!(note.chosen(), Some(Next::Dialog(title)) if title == "a title"));
            assert!(!note.asks() && note.chosen().is_none());
            let note = laid(note);
            assert_eq!(
                with(&note, ".acts", |acts| acts.final_layout().size.height),
                [0.0]
            );
            let mut note = note;
            note.press(choose, 9.0);
            assert_eq!(note.release_at(choose), None);
            assert_eq!(note.key(&escape, false, 9.0), None, "the dialog is open");
        }
    }

    /// **The buttons act once the card has been shown for half a second**, counted from the frame
    /// it was first in. A press before that is nothing, whenever it is let go, and so is Space.
    #[test]
    fn a_button_acts_once_the_card_has_settled() {
        use winit::keyboard::{Key, NamedKey};
        let mut note = laid(all_of(3));
        let choose = with(&note, ".choose", |node| {
            let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
            (at.x + size.width / 2.0, at.y + size.height / 2.0)
        })[0];
        let space = Key::Character(" ".into());
        note.key(&Key::Named(NamedKey::Tab), false, 0.0);
        let both = |note: &mut Note, now: f64| {
            note.press(choose, now);
            (note.release_at(choose), note.key(&space, false, now))
        };
        assert_eq!(
            both(&mut note, 60.0),
            (None, None),
            "it was in no frame yet"
        );
        note.seen(100.0);
        note.seen(100.4);
        assert_eq!(both(&mut note, 100.49), (None, None));
        let acts = (Some(Act::Choose), Some(Act::Cancel));
        assert_eq!(both(&mut note, 100.5), acts);
        // Pressed too soon and let go in time.
        note.press(choose, 100.4);
        assert_eq!(note.release_at(choose), None);
        // A question over it takes the release, and it is in front of nobody meanwhile.
        note.press(choose, 101.0);
        note.covered();
        assert_eq!(note.release_at(choose), None);
        assert_eq!(both(&mut note, 200.0), (None, None));
        note.seen(200.0);
        assert_eq!(both(&mut note, 200.4), (None, None));
        assert_eq!(both(&mut note, 200.5), acts);
        // Escape saves nothing, and need not wait.
        note.covered();
        let escape = Key::Named(NamedKey::Escape);
        assert_eq!(note.key(&escape, false, 200.0), Some(Act::Cancel));
    }

    /// **The document is built once**: a window that changes size lays out the one there is, and
    /// the names stay where they were scrolled to.
    #[test]
    fn a_new_size_keeps_the_document() {
        let mut note = laid(all_of(1024));
        note.wheel((640.0, 300.0), (0.0, -600.0));
        note.lay_out((520, 500), 1.0, Theme::Light, Contrast::Standard, 0.0);
        assert_eq!(scrolled(&note), 600.0);
        assert!(spans(&note, ".kept")[0].1 < 500.0);
        note.lay_out((520, 500), 1.0, Theme::Dark, Contrast::Standard, 0.0);
        assert_eq!(scrolled(&note), 0.0, "a theme is a new document");
    }

    /// The longest names there are, in the widest letters, wrap inside the card. One needs no
    /// scroll, and more than the desk has room for scroll and leave the rest of the card in sight.
    #[test]
    fn the_longest_names_fit() {
        let long = "W".repeat(CopiesAsked::NAME_CHARS);
        for n in [1, 3, 7] {
            let note = laid(note(u32::MAX, &vec![&*long; n]));
            assert_eq!(scrolls(&note), n > 1, "{n} names");
            assert!(spans(&note, ".note")[0].1 < DESK.1);
            for wide in with(&note, ".note, .name", |node| {
                let layout = node.final_layout();
                layout.scrollable_overflow_rect.right - layout.size.width
            }) {
                assert!(wide <= 0.0, "{wide} past the edge");
            }
        }
    }

    fn outside(name: &str) -> Note {
        Note::outside(&SecretText::new(name), "Files")
    }

    /// **The card before another program names the file and the app that asked, and says that
    /// Kotton has no app for it and that a readable copy is on the computer.** Its button says yes once.
    #[test]
    fn the_card_before_another_program_says_what_it_opens() {
        let mut note = laid(outside("a <b>.pdf"));
        let said = |selector| with(&note, selector, |node| node.text_content());
        assert_eq!(
            said(".heading"),
            ["Files wants to open “a <b>.pdf” externally"]
        );
        assert_eq!(
            said(".kept"),
            [
                "Kotton doesn't have an app for this kind of file yet.",
                "A readable copy stays on this computer until you're done or Kotton locks. A power \
                 cut, or a program using it, can keep it longer."
            ]
        );
        assert_eq!(said(".act"), ["Cancel", "Continue"]);
        assert!(said(".names").is_empty());
        assert!(note.is_outside() && !laid(all_of(1)).is_outside());
        assert!(matches!(note.chosen(), Some(Next::Program)));
        assert!(!note.asks() && note.chosen().is_none());
    }

    /// **The name on it is drawn as the names of copies are**, and the longest that is drawn
    /// leaves the buttons in the smallest window.
    #[test]
    fn the_name_of_a_file_to_open_cannot_hide_or_push_the_buttons_away() {
        let note = laid(outside("a\u{202e}fdp.exe\nb"));
        assert_eq!(
            with(&note, ".heading", |line| line.text_content()),
            ["Files wants to open “a\u{fffd}fdp.exe\u{fffd}b” externally"]
        );
        let mut note = outside(&"W".repeat(5000));
        note.lay_out((520, 660), 1.0, Theme::Light, Contrast::Standard, 0.0);
        assert!(spans(&note, ".note")[0].0 >= 0.0);
        assert!(spans(&note, ".acts")[0].1 <= 660.0);
    }

    /// **A title starts with the app's name, drawn as a file's is**, and with what would be done
    /// where there is no name. One name of a file is in it only where it is the one file.
    #[test]
    fn a_title_says_which_app_wants_what() {
        let save = |asker: &str, count: u32, names: &[&str]| {
            let names = names.iter().map(|n| (*n).to_owned()).collect();
            let note = Note::new(CopiesAsked { count, names }, "a title".to_owned(), asker);
            note.heading().to_owned()
        };
        let open = |asker: &str| {
            let note = Note::outside(&SecretText::new("a.pdf"), asker);
            note.heading().to_owned()
        };
        assert_eq!(
            save("Files", 1, &["a.pdf"]),
            "Files wants to save “a.pdf” to this computer"
        );
        for names in [&[][..], &["a.pdf", "b.txt"]] {
            assert_eq!(
                save("Files", 1, names),
                "Files wants to save 1 file to this computer"
            );
        }
        for unnamed in ["", " \n"] {
            assert_eq!(open(unnamed), "Open “a.pdf” externally");
            assert_eq!(
                save(unnamed, 3, &["a.pdf"]),
                "Save 3 files to this computer"
            );
        }
        assert_eq!(
            open("a\u{202e}b\nc"),
            "a\u{fffd}b\u{fffd}c wants to open “a.pdf” externally"
        );
        assert_eq!(
            open(&"W".repeat(5000)),
            format!(
                "{}… wants to open “a.pdf” externally",
                "W".repeat(APP_CHARS - 1)
            )
        );
    }

    /// **The longest names of an app and of a file wrap in the title**, and leave the buttons in
    /// the smallest window.
    #[test]
    fn the_longest_title_leaves_the_buttons_in_the_smallest_window() {
        let long = "W".repeat(5000);
        let one = CopiesAsked {
            count: 1,
            names: vec![long.clone()],
        };
        for mut note in [
            Note::outside(&SecretText::new(&*long), &long),
            Note::new(one, "a title".to_owned(), &long),
        ] {
            note.lay_out((520, 660), 1.0, Theme::Light, Contrast::Standard, 0.0);
            assert!(spans(&note, ".note")[0].0 >= 0.0);
            assert!(spans(&note, ".acts")[0].1 <= 660.0);
            for wide in with(&note, ".note, .heading", |node| {
                let layout = node.final_layout();
                layout.scrollable_overflow_rect.right - layout.size.width
            }) {
                assert!(wide <= 0.0, "{wide} past the edge");
            }
        }
    }

    /// Only Unicode is told, and only so many; the rest are counted.
    #[test]
    fn what_cannot_be_told_is_counted() {
        #[cfg(unix)]
        let (root, odd) = {
            use std::os::unix::ffi::OsStringExt as _;
            ("/", std::ffi::OsString::from_vec(b"/\xff".to_vec()))
        };
        #[cfg(windows)]
        let (root, odd) = {
            use std::os::windows::ffi::OsStringExt as _;
            ("C:\\", std::ffi::OsString::from_wide(&[67, 58, 92, 0xd800]))
        };
        let good = PathBuf::from(format!("{root}a"));
        let told = Picked::of(Some(vec![odd.into(), good.clone(), "part".into()]));
        assert_eq!((told.shown, told.dropped), (true, 2));
        assert_eq!(told.paths, [format!("{root}a")]);
        let told = Picked::of(Some(vec![good; MOST + 3]));
        assert_eq!((told.paths.len(), told.dropped), (MOST, 3));
    }
}
