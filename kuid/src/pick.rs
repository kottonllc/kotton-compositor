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

/// The dialog that is open.
pub(crate) struct Picking {
    pub(crate) id: u64,
    /// The surface it was asked for.
    pub(crate) handle: kotton_wire::SurfaceHandle,
    /// Where copies are being saved: what of.
    pub(crate) note: Option<Note>,
}

/// **What is being copied out, said in Kotton's own window while the dialog is open**: a card over
/// the app's window that takes no input. `kuid` draws it, from what the daemon named, and no app
/// can.
pub(crate) struct Note {
    saving: CopiesAsked,
    pub(crate) doc: Option<Box<dyn blitz_dom::Document>>,
    built: Option<((u32, u32), Theme, Contrast)>,
    pub(crate) raster: SurfaceBuffer,
}

impl Note {
    /// The size of its document, in logical pixels: it holds the longest names whole. What the
    /// card leaves of it is transparent.
    const SIZE: (f64, f64) = (460.0, 280.0);

    pub(crate) fn new(saving: CopiesAsked) -> Self {
        Self {
            saving,
            doc: None,
            built: None,
            raster: SurfaceBuffer::new(),
        }
    }

    /// Where it is on a desk whose free part is `work`, for a window whose contents are at `over`:
    /// at the top of them, in the middle, and never past the edge of the desk.
    pub(crate) fn rect(over: kurbo::Rect, work: kurbo::Rect) -> kurbo::Rect {
        let (w, h) = (Self::SIZE.0.min(work.width()), Self::SIZE.1);
        let x = (over.center().x - w / 2.0).min(work.x1 - w).max(work.x0);
        let y = over.y0.min(work.y1 - h).max(work.y0);
        kurbo::Rect::from_origin_size((x, y), (w, h))
    }

    /// Lay it out, building it again only when what it was built from is not what it is now.
    pub(crate) fn lay_out(
        &mut self,
        size: (u32, u32),
        scale: f32,
        theme: Theme,
        contrast: Contrast,
    ) {
        let key = (size, theme, contrast);
        if self.built == Some(key) {
            return;
        }
        let html = self.html(theme, contrast);
        self.doc = Some(crate::document_at(&html, size, scale));
        self.built = Some(key);
        self.raster.invalidate();
    }

    /// Let go of its pixels, which belong to the window they were drawn in. It is drawn again.
    pub(crate) fn release(&mut self) {
        self.raster.release();
        self.built = None;
    }

    /// The sentence on the card.
    pub(crate) fn text(&self) -> String {
        let CopiesAsked { count, names } = &self.saving;
        let mut named = names.join(", ");
        let more = (*count as usize).saturating_sub(names.len());
        if more > 0 && !named.is_empty() {
            named = format!("{named} and {more} more");
        }
        let (what, they) = if *count == 1 {
            ("a copy of 1 file", "It will be an ordinary file")
        } else {
            ("copies of files", "They will be ordinary files")
        };
        let what = what.replace("of files", &format!("of {count} files"));
        let colon = if named.is_empty() { "" } else { ": " };
        format!("Saving {what}{colon}{named}. {they} on this computer, not sealed.")
    }

    fn html(&self, theme: Theme, contrast: Contrast) -> String {
        format!(
            "<html data-theme=\"{theme}\" data-contrast=\"{contrast}\"><head><style>{TOKENS_CSS}\n\
             html, body {{ margin: 0; padding: 0; background: transparent; }}\n\
             body {{ padding: var(--space-3) var(--space-5); font-family: var(--font-ui); }}\n\
             .note {{ box-sizing: border-box; padding: var(--space-3) var(--space-4);\n\
               background: var(--door-card); border-radius: var(--radius-md);\n\
               border: var(--border-hairline) solid var(--door-edge); color: var(--door-text);\n\
               font-size: var(--text-footnote); line-height: var(--leading-footnote);\n\
               overflow-wrap: anywhere; }}\n\
             </style></head><body><div class=\"note\" role=\"status\">{text}</div></body></html>",
            theme = theme.attr(),
            contrast = contrast.attr(),
            text = escaped(&self.text()),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(count: u32, names: &[&str]) -> Note {
        let names = names.iter().map(|n| (*n).to_owned()).collect();
        Note::new(CopiesAsked { count, names })
    }

    #[test]
    fn the_note_says_what_is_copied_out_and_that_it_is_not_sealed() {
        assert_eq!(
            note(3, &["a.pdf", "b.txt", "c.png"]).text(),
            "Saving copies of 3 files: a.pdf, b.txt, c.png. They will be ordinary files on this \
             computer, not sealed."
        );
        assert_eq!(
            note(5, &["a.pdf", "b.txt", "c.png"]).text(),
            "Saving copies of 5 files: a.pdf, b.txt, c.png and 2 more. They will be ordinary \
             files on this computer, not sealed."
        );
        assert_eq!(
            note(1, &["a.pdf"]).text(),
            "Saving a copy of 1 file: a.pdf. It will be an ordinary file on this computer, not \
             sealed."
        );
        let page = note(1, &["<b>a</b>"]).html(Theme::Light, Contrast::Standard);
        assert!(page.contains("&lt;b&gt;a&lt;/b&gt;") && !page.contains("<b>"));
    }

    /// The longest names there are, in the widest letters, are inside the note's document.
    #[test]
    fn the_longest_names_fit() {
        let long = "W".repeat(CopiesAsked::NAME_CHARS);
        let mut note = note(u32::MAX, &[&long, &long, &long]);
        let (w, h) = (Note::SIZE.0 as u32, Note::SIZE.1 as u32);
        note.lay_out((w, h), 1.0, Theme::Light, Contrast::Standard);
        let mut doc = note.doc.take().unwrap();
        doc.inner_mut().resolve(0.0);
        let doc = doc.inner();
        let card = doc.get_node(doc.query_selector(".note").unwrap().unwrap());
        let card = card.unwrap();
        let (at, size) = (card.absolute_position(0.0, 0.0), card.final_layout().size);
        assert!(at.y + size.height < h as f32, "{at:?} {size:?}");
        assert!(at.x > 0.0 && at.x + size.width < w as f32);
        assert!(card.final_layout().scrollable_overflow_rect.right <= size.width);
    }

    #[test]
    fn the_note_stays_on_the_desk() {
        let work = kurbo::Rect::new(0.0, 30.0, 1000.0, 700.0);
        for over in [
            kurbo::Rect::new(-500.0, 40.0, 60.0, 400.0),
            kurbo::Rect::new(900.0, 650.0, 1500.0, 1000.0),
        ] {
            let rect = Note::rect(over, work);
            assert_eq!(work.union(rect), work, "{rect:?}");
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
