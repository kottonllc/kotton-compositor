// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the dock answers to: a press and a release on the same part of it.

use super::tokens::Theme;
use super::view::{files_rect, half_rect, Files, Rect};

/// What Files is called where the contract lists the open windows: the name in its manifest,
/// as the person approved it. The list has no app's id.
const FILES_NAME: &str = "Files";

/// A part of the dock that does something when it is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Half(Theme),
    Files,
}

/// What a click asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// Draw the desk again: its theme has changed.
    Redraw,
    /// Open Files, or bring it back.
    OpenFiles,
}

#[derive(Debug, Default)]
pub struct Dock {
    theme: Theme,
    files: Files,
    /// The part a press landed on, until it is let go.
    pressed: Option<Part>,
}

impl Dock {
    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn files(&self) -> Files {
        self.files
    }

    /// Take the names of the apps with an open window, minimised or not, one for each window.
    /// Answers whether the dock is drawn differently for it.
    pub fn windows<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) -> bool {
        let files = match names.into_iter().any(|name| name == FILES_NAME) {
            true => Files::Open,
            false => Files::Closed,
        };
        std::mem::replace(&mut self.files, files) != files
    }

    pub fn press(&mut self, x: f32, y: f32) {
        self.pressed = part_at(x, y);
    }

    /// What was clicked, when the press and the release were on the same part. The half for
    /// the theme that is drawn already does nothing.
    pub fn release(&mut self, x: f32, y: f32) -> Option<Click> {
        let part = self.pressed.take()?;
        if part_at(x, y) != Some(part) {
            return None;
        }
        match part {
            Part::Half(theme) if theme == self.theme => None,
            Part::Half(theme) => {
                self.theme = theme;
                Some(Click::Redraw)
            }
            Part::Files => Some(Click::OpenFiles),
        }
    }
}

fn part_at(x: f32, y: f32) -> Option<Part> {
    let within = |(left, top, right, bottom): Rect| {
        (left as f32..right as f32).contains(&x) && (top as f32..bottom as f32).contains(&y)
    };
    [
        (Part::Half(Theme::Light), half_rect(Theme::Light)),
        (Part::Half(Theme::Dark), half_rect(Theme::Dark)),
        (Part::Files, files_rect()),
    ]
    .into_iter()
    .find_map(|(part, rect)| within(rect).then_some(part))
}
