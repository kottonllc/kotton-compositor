// SPDX-License-Identifier: AGPL-3.0-or-later
//! **The computer's own file dialogs**: which one the daemon asked for, what it says, and what the
//! person picked, as the daemon is told it.
//!
//! What was picked goes to the daemon and nowhere else. This module reads none of it and logs
//! nothing, and `scripts/hygiene.sh` holds that it names no call that would.
//!
//! The title is read by the computer's own dialog, which on Linux is another program, so it says
//! how many files and not which. Which ones is on [`Note`], in Kotton's own window.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use kotton_wire::kuid_ipc::{CompositorEvent, ComputerPick, CopiesAsked};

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

/// The dialogs, and the runtime their answers are awaited on.
pub(crate) struct Picker {
    pub(crate) dialogs: Box<dyn Dialogs>,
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

/// The dialog that is open, or the card that comes before it.
pub(crate) struct Picking {
    pub(crate) id: u64,
    /// The surface it was asked for.
    pub(crate) handle: kotton_wire::SurfaceHandle,
    /// Where copies are being saved: what of.
    pub(crate) note: Option<Note>,
}

/// What a person can ask of the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Open the computer's dialog.
    Choose,
    /// Save nothing.
    Cancel,
}

/// **What is being copied out, said in Kotton's own window before the dialog opens and until it
/// ends**: a card over the app's window with every name the daemon gave, in its order. The names
/// scroll where they do not fit. The dialog opens by a button on the card, so every name can be
/// reached first, also where the dialog keeps input from the window under it. `kuid` draws the
/// card, and no app can.
pub(crate) struct Note {
    count: u32,
    named: usize,
    /// The names as the document has them, written once: there can be a thousand.
    rows: String,
    pub(crate) doc: Option<Box<dyn blitz_dom::Document>>,
    /// What the document was built in, and the size and scale it is laid out at.
    built: Option<(Theme, Contrast)>,
    laid: Option<((u32, u32), f32)>,
    /// The title of the dialog to open, until the person asks for it.
    asks: Option<String>,
    /// The button the keyboard is on.
    focus: Option<Act>,
    /// Where the left button went down, while it is down and was on the card.
    pressed: Option<Option<Act>>,
    pub(crate) raster: SurfaceBuffer,
}

impl Note {
    const WIDTH: f64 = 460.0;

    /// The height of its document, in logical pixels, before the desk limits it: at least what
    /// the longest names need. What the card leaves of it is transparent.
    fn height(&self) -> f64 {
        190.0 + 68.0 * self.named as f64
    }

    /// A card that asks about `saving`, before a dialog called `title`.
    pub(crate) fn new(saving: CopiesAsked, title: String) -> Self {
        let mut rows = String::new();
        for name in &saving.names {
            rows.push_str("<div class=\"name\" role=\"listitem\">");
            rows.push_str(&escaped(name));
            rows.push_str("</div>");
        }
        Self {
            count: saving.count,
            named: saving.names.len(),
            rows,
            doc: None,
            built: None,
            laid: None,
            asks: Some(title),
            focus: None,
            pressed: None,
            raster: SurfaceBuffer::new(),
        }
    }

    /// Where it is on a desk whose free part is `work`, for a window whose contents are at `over`:
    /// at the top of them, in the middle, and never past the edge of the desk.
    pub(crate) fn rect(&self, over: kurbo::Rect, work: kurbo::Rect) -> kurbo::Rect {
        let w = Self::WIDTH.min(work.width());
        let h = self.height().min(work.height());
        let x = (over.center().x - w / 2.0).min(work.x1 - w).max(work.x0);
        let y = over.y0.min(work.y1 - h).max(work.y0);
        kurbo::Rect::from_origin_size((x, y), (w, h))
    }

    /// Lay it out, if it is not laid out so already. It is built once for a theme: a new size
    /// lays out the same document, which stays where it was scrolled to.
    pub(crate) fn lay_out(
        &mut self,
        size: (u32, u32),
        scale: f32,
        theme: Theme,
        contrast: Contrast,
        now: f64,
    ) {
        let (built, laid) = (Some((theme, contrast)), Some((size, scale)));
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
        let mut class = "note".to_owned();
        if self.asks.is_some() {
            class.push_str(" asks");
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
    }

    /// Whether `(x, y)` of its document is in what `selector` finds.
    fn is_on(&self, selector: &str, (x, y): (f32, f32)) -> bool {
        let Some(doc) = self.doc.as_ref() else {
            return false;
        };
        let doc = doc.inner();
        let found = doc.query_selector(selector).ok().flatten();
        found.and_then(|id| doc.get_node(id)).is_some_and(|node| {
            let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
            (at.x..at.x + size.width).contains(&x) && (at.y..at.y + size.height).contains(&y)
        })
    }

    /// Whether a point is on the card, and not on what its document leaves transparent.
    pub(crate) fn is_on_the_card(&self, at: (f32, f32)) -> bool {
        self.is_on(".note", at)
    }

    /// The button a point is on, while the card asks.
    fn act_at(&self, at: (f32, f32)) -> Option<Act> {
        self.asks.as_ref()?;
        let on = |(selector, act)| self.is_on(selector, at).then_some(act);
        [(".choose", Act::Choose), (".cancel", Act::Cancel)]
            .into_iter()
            .find_map(on)
    }

    /// The left button goes down on the card.
    pub(crate) fn press(&mut self, at: (f32, f32)) {
        self.pressed = Some(self.act_at(at));
    }

    /// The left button comes up. `None` where its press was not the card's; otherwise what was
    /// asked for, which is a button only when the press and the release are both on it.
    pub(crate) fn release_at(&mut self, at: (f32, f32)) -> Option<Option<Act>> {
        let pressed = self.pressed.take()?;
        Some(pressed.filter(|act| self.act_at(at) == Some(*act)))
    }

    /// The person chose to pick a folder: the title of the dialog to open, once. The card stays,
    /// with no buttons.
    pub(crate) fn chosen(&mut self) -> Option<String> {
        self.focus = None;
        self.laid = None;
        self.asks.take()
    }

    /// Whether it waits for one of its buttons, and no dialog is open yet.
    pub(crate) fn asks(&self) -> bool {
        self.asks.is_some()
    }

    /// Take a wheel step at `at` of its document. Returns whether the card is there: one that
    /// is there and has nothing to scroll still covers what is behind it.
    pub(crate) fn wheel(&mut self, at: (f32, f32), (dx, dy): (f64, f64)) -> bool {
        if !self.is_on_the_card(at) {
            return false;
        }
        let (x, y) = at;
        if let Some(doc) = self.doc.as_mut() {
            crate::wheel_into_layer(doc.as_mut(), x, y, dx, dy);
            self.raster.invalidate();
        }
        true
    }

    /// A key goes down. Escape cancels. Tab goes to a button and on to the other, and Space
    /// presses the one it is on. Enter does nothing: one typed for the app as the card came must
    /// not open the dialog. The keys that scroll a page scroll the names.
    pub(crate) fn key(&mut self, key: &winit::keyboard::Key, repeat: bool) -> Option<Act> {
        use winit::keyboard::{Key, NamedKey};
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
                Key::Character(typed) if typed == " " => return self.focus.filter(|_| !repeat),
                _ => {}
            }
        }
        let mut doc = doc.inner_mut();
        let list = doc.query_selector(".names").ok().flatten()?;
        let height = doc.get_node(list)?.final_layout().size.height;
        let (dx, dy) = crate::key_scroll_pixels(key, height.into())?;
        doc.scroll_node_by_has_changed(list, dx, dy, |_| {});
        self.raster.invalidate();
        None
    }

    /// Let go of its pixels, which belong to the window they were drawn in. It is drawn again.
    pub(crate) fn release(&mut self) {
        self.raster.release();
        self.built = None;
    }

    /// What the card is headed.
    fn heading(&self) -> String {
        match self.count {
            1 => "Save a copy of 1 file".to_owned(),
            count => format!("Save copies of {count} files"),
        }
    }

    /// What it says where the names given are not as many as the files.
    fn unlisted(&self) -> Option<String> {
        let (count, named) = (self.count as usize, self.named);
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
        let unlisted = self.unlisted().map_or(String::new(), |said| {
            format!("<div class=\"unlisted\">{said}</div>")
        });
        let kept = if self.count == 1 {
            "It will be an ordinary file"
        } else {
            "They will be ordinary files"
        };
        format!(
            "<html data-theme=\"{theme}\" data-contrast=\"{contrast}\"><head><style>{TOKENS_CSS}\n\
             html, body {{ margin: 0; padding: 0; height: 100%; background: transparent; }}\n\
             body {{ box-sizing: border-box; padding: var(--space-3) var(--space-5);\n\
               display: flex; flex-direction: column; font-family: var(--font-ui); }}\n\
             .note {{ box-sizing: border-box; min-height: 0; padding: var(--space-3) var(--space-4);\n\
               display: flex; flex-direction: column; gap: var(--space-2);\n\
               background: var(--door-card); border-radius: var(--radius-md);\n\
               border: var(--border-hairline) solid var(--door-edge); color: var(--door-text);\n\
               font-size: var(--text-footnote); line-height: var(--leading-footnote); }}\n\
             .heading, .unlisted, .scroll, .kept, .acts {{ flex: none; }}\n\
             .heading {{ font-size: var(--text-callout); font-weight: var(--weight-medium); }}\n\
             .names {{ min-height: 0; overflow-y: auto; }}\n\
             .name {{ padding: var(--space-1) 0; white-space: pre-wrap; overflow-wrap: anywhere;\n\
               border-top: var(--border-hairline) solid var(--door-quiet); }}\n\
             .scroll {{ display: none; }}\n\
             .scrolls .scroll {{ display: block; }}\n\
             .scroll, .kept {{ color: var(--door-text-quiet); }}\n\
             .acts {{ display: none; gap: var(--space-3); }}\n\
             .asks .acts {{ display: flex; }}\n\
             .act {{ flex: 1; display: flex; align-items: center; justify-content: center;\n\
               min-height: var(--space-10); border-radius: var(--btn-radius);\n\
               font-size: var(--text-callout); font-weight: var(--weight-medium); }}\n\
             .choose {{ background: var(--door-primary); color: var(--door-primary-text); }}\n\
             .cancel {{ background: var(--door-quiet); color: var(--door-quiet-text); }}\n\
             .on-choose .choose, .on-cancel .cancel {{ box-shadow: var(--door-focus); }}\n\
             </style></head><body><div class=\"note\" role=\"dialog\" aria-label=\"{heading}\">\
             <div class=\"heading\">{heading}</div>\
             <div class=\"names\" role=\"list\">{rows}</div>{unlisted}\
             <div class=\"scroll\">Scroll to see every name listed.</div>\
             <div class=\"kept\">{kept} on this computer, outside Kotton.</div>\
             <div class=\"acts\"><div class=\"act cancel\" role=\"button\">Cancel</div>\
             <div class=\"act choose\" role=\"button\">Choose a folder…</div></div>\
             </div></body></html>",
            theme = theme.attr(),
            contrast = contrast.attr(),
            heading = self.heading(),
            rows = self.rows,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(count: u32, names: &[&str]) -> Note {
        let names = names.iter().map(|n| (*n).to_owned()).collect();
        Note::new(CopiesAsked { count, names }, "a title".to_owned())
    }

    /// `n` names, each its own.
    fn names(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("Letter {i}.pdf")).collect()
    }

    fn all_of(n: usize) -> Note {
        let (count, names) = (n as u32, names(n));
        Note::new(CopiesAsked { count, names }, "a title".to_owned())
    }

    const DESK: kurbo::Rect = kurbo::Rect::new(0.0, 0.0, 1280.0, 700.0);

    /// Laid out where a desk this size has it.
    fn laid(mut note: Note) -> Note {
        let rect = note.rect(DESK, DESK);
        let size = (rect.width() as u32, rect.height() as u32);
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
            (1, "Save a copy of 1 file"),
            (3, "Save copies of 3 files"),
            (40, "Save copies of 40 files"),
            (1024, "Save copies of 1024 files"),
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
            assert!(spans(&note, ".kept")[0].1 < DESK.height() as f32);

            let on = (Note::WIDTH as f32 / 2.0, (list.0 + list.1) / 2.0);
            assert!(note.wheel(on, (0.0, -60.0)));
            assert_eq!(scrolled(&note), 60.0);
            assert!(note.wheel(on, (0.0, -1e6)));
            assert!(
                (scrolled(&note) - far).abs() < 1.5,
                "{} of {far}",
                scrolled(&note)
            );

            assert_eq!(note.key(&Key::Named(NamedKey::Home), false), None);
            assert_eq!(scrolled(&note), 0.0);
            assert_eq!(note.key(&Key::Named(NamedKey::End), false), None);
            assert!((scrolled(&note) - far).abs() < 1.5);
        }
        // A card with room for all its names covers what is behind it too.
        let mut short = laid(all_of(3));
        assert!(short.wheel((230.0, 40.0), (0.0, -60.0)));
        assert_eq!(scrolled(&short), 0.0);
        assert!(!short.wheel((2.0, 2.0), (0.0, -60.0)), "beside the card");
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
                note.press(down);
                assert_eq!(note.release_at(up), Some(act));
            }
            assert_eq!(note.release_at(choose), None, "a release with no press");

            let space = Key::Character(" ".into());
            let (tab, enter) = (Key::Named(NamedKey::Tab), Key::Named(NamedKey::Enter));
            assert_eq!(
                note.key(&space, false),
                None,
                "the keyboard is on no button"
            );
            for act in [Act::Cancel, Act::Choose, Act::Cancel, Act::Choose] {
                assert_eq!(note.key(&tab, false), None);
                assert_eq!(note.key(&enter, false), None);
                assert_eq!(note.key(&space, true), None, "it is held down");
                assert_eq!(note.key(&space, false), Some(act));
            }
            let escape = Key::Named(NamedKey::Escape);
            assert_eq!(note.key(&escape, false), Some(Act::Cancel));

            assert_eq!(note.chosen().as_deref(), Some("a title"));
            assert!(!note.asks() && note.chosen().is_none());
            let note = laid(note);
            assert_eq!(
                with(&note, ".acts", |acts| acts.final_layout().size.height),
                [0.0]
            );
            let mut note = note;
            note.press(choose);
            assert_eq!(note.release_at(choose), Some(None), "it is on the card");
            assert_eq!(note.key(&escape, false), None, "the dialog is open");
        }
    }

    /// **The document is built once**: a window that changes size lays out the one there is, and
    /// the names stay where they were scrolled to.
    #[test]
    fn a_new_size_keeps_the_document() {
        let mut note = laid(all_of(1024));
        assert!(note.wheel((230.0, 200.0), (0.0, -600.0)));
        note.lay_out((460, 500), 1.0, Theme::Light, Contrast::Standard, 0.0);
        assert_eq!(scrolled(&note), 600.0);
        assert!(spans(&note, ".kept")[0].1 < 500.0);
        note.lay_out((460, 500), 1.0, Theme::Dark, Contrast::Standard, 0.0);
        assert_eq!(scrolled(&note), 0.0, "a theme is a new document");
    }

    /// The longest names there are, in the widest letters, wrap inside the card, and as many as
    /// the desk has room for need no scroll.
    #[test]
    fn the_longest_names_fit() {
        let long = "W".repeat(CopiesAsked::NAME_CHARS);
        for n in [1, 3, 7] {
            let note = laid(note(u32::MAX, &vec![&*long; n]));
            assert!(!scrolls(&note), "{n} names");
            let height = note.rect(DESK, DESK).height() as f32;
            assert!(spans(&note, ".note")[0].1 < height);
            for wide in with(&note, ".note, .name", |node| {
                let layout = node.final_layout();
                layout.scrollable_overflow_rect.right - layout.size.width
            }) {
                assert!(wide <= 0.0, "{wide} past the edge");
            }
        }
    }

    #[test]
    fn the_note_stays_on_the_desk() {
        let work = kurbo::Rect::new(0.0, 30.0, 1000.0, 700.0);
        for over in [
            kurbo::Rect::new(-500.0, 40.0, 60.0, 400.0),
            kurbo::Rect::new(900.0, 650.0, 1500.0, 1000.0),
        ] {
            for n in [1, 40] {
                let rect = all_of(n).rect(over, work);
                assert_eq!(work.union(rect), work, "{rect:?}");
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
