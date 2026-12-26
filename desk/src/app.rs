// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desk as the contract sees it.

use std::cell::RefCell;

use kotton_sdk::_generated::kotton::app::surface::{InputEvent, PointerKind};
use kotton_sdk::app::launch;
use kotton_sdk::identity::read_identity;
use kotton_sdk::layer::{create_panel, list_windows, windows_changed, PanelEdge, Size};
use kotton_sdk::surface::Surface;
use kotton_sdk::Guest;

use crate::dock::{Click, Dock};
use crate::view::{desk_html, dock_html, dock_size, Motion, Person};

/// The app Files is. The desk names this one id; the contract has no call that says what is
/// installed.
const FILES: &str = "kotton.files";

struct Drawn {
    ground: Surface,
    /// Where the dock is drawn.
    strip: Surface,
    person: Person,
    dock: Dock,
}

impl Drawn {
    fn draw(&self) -> Result<(), String> {
        let theme = self.dock.theme();
        // The contract has no call that says the person asked for less motion.
        commit(&self.ground, &desk_html(theme, Motion::Full))?;
        self.draw_dock()
    }

    fn draw_dock(&self) -> Result<(), String> {
        let html = dock_html(self.dock.theme(), &self.person, self.dock.files());
        commit(&self.strip, &html)
    }
}

/// Replaces what `surface` shows with `html`, whole.
fn commit(surface: &Surface, html: &str) -> Result<(), String> {
    // The format byte for a page of HTML.
    let mut patch = vec![0x01];
    patch.extend_from_slice(html.as_bytes());
    surface.commit(&patch)
}

thread_local! {
    static DRAWN: RefCell<Option<Drawn>> = const { RefCell::new(None) };
}

struct Desk;

impl Guest for Desk {
    /// The designated app's first surface is the background, so no other is asked for.
    fn on_launch(ground: Surface, _args: Vec<(String, String)>) -> Result<(), String> {
        // A name that cannot be read is no reason to have no desk.
        let name = match read_identity() {
            Ok(identity) => identity.display_name.unwrap_or_default(),
            Err(_) => {
                eprintln!("desk: the call to read the person's identity failed");
                String::new()
            }
        };
        let person = Person::new(&name);
        let (width, height) = dock_size(&person);
        let drawn = Drawn {
            ground,
            strip: create_panel(PanelEdge::Bottom, Size { width, height })?,
            person,
            dock: Dock::default(),
        };
        drawn.draw()?;
        DRAWN.with(|cell| *cell.borrow_mut() = Some(drawn));
        Ok(())
    }

    fn on_input(surface: &Surface, event: InputEvent) {
        let InputEvent::Pointer(at) = event else {
            return;
        };
        DRAWN.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(drawn) = slot.as_mut() else { return };
            if surface.ordinal() != drawn.strip.ordinal() {
                return;
            }
            let click = match at.kind {
                PointerKind::Press => {
                    drawn.dock.press(at.x, at.y);
                    None
                }
                PointerKind::Release => drawn.dock.release(at.x, at.y),
                _ => None,
            };
            match click {
                Some(Click::Redraw) => {
                    if let Err(e) = drawn.draw() {
                        eprintln!("desk: the other theme was not drawn: {e}");
                    }
                }
                // The one ask for all three: the daemon opens Files, or raises its window
                // when it is open, or brings the window back when it is minimised.
                Some(Click::OpenFiles) => {
                    if let Err(e) = launch(FILES, None) {
                        eprintln!("desk: Files was not asked for: {e}");
                    }
                }
                None => {}
            }
        });
    }

    /// The host says when the open windows have changed, and nothing about how.
    fn on_message(msg: String) -> Result<(), String> {
        if !windows_changed(&msg) {
            return Ok(());
        }
        let windows = list_windows();
        DRAWN.with(|cell| {
            let mut slot = cell.borrow_mut();
            let Some(drawn) = slot.as_mut() else {
                return Ok(());
            };
            match drawn.dock.windows(windows.iter().map(|w| w.name.as_str())) {
                true => drawn.draw_dock(),
                false => Ok(()),
            }
        })
    }

    fn on_surface_error(reason: String) {
        eprintln!("desk: kuid refused a page: {reason}");
    }

    fn on_terminate() -> Result<(), String> {
        Ok(())
    }
}

kotton_sdk::export_app!(Desk);
