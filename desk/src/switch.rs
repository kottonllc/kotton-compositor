// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one control on the desk: which theme is drawn, and the press that changes it.

use super::tokens::Theme;
use super::view::half_rect;

#[derive(Debug, Default)]
pub struct Switch {
    theme: Theme,
    /// The half a press landed on, until it is let go.
    pressed: Option<Theme>,
}

impl Switch {
    pub fn theme(&self) -> Theme {
        self.theme
    }

    pub fn press(&mut self, x: f32, y: f32) {
        self.pressed = half_at(x, y);
    }

    /// Whether the theme changed. It does when the press and the release were on the half
    /// for the other theme.
    pub fn release(&mut self, x: f32, y: f32) -> bool {
        match self.pressed.take() {
            Some(theme) if theme != self.theme && half_at(x, y) == Some(theme) => {
                self.theme = theme;
                true
            }
            _ => false,
        }
    }
}

fn half_at(x: f32, y: f32) -> Option<Theme> {
    [Theme::Light, Theme::Dark].into_iter().find(|&theme| {
        let (left, top, right, bottom) = half_rect(theme);
        (left as f32..right as f32).contains(&x) && (top as f32..bottom as f32).contains(&y)
    })
}
