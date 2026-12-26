// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the daemon would send kuid for this desk, on standard output: the background and the
//! dock, opened and drawn. `scripts/desk.sh` writes it to kuid.
//!
//!   frames <light|dark> <width> <height> [name] [open]
//!
//! `open` draws the dock as it is while Files is open.

// The desk is a component and not a library another crate can name.
#[path = "../src/tokens.rs"]
#[allow(dead_code)]
mod tokens;
#[path = "../src/view.rs"]
#[allow(dead_code)]
mod view;

use std::io::Write as _;

use tokens::Theme;
use view::{desk_html, dock_html, dock_size, Files, Motion, Person};

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (theme, width, height) = match args.as_slice() {
        [t, w, h, ..] if t == "light" => (Theme::Light, w, h),
        [t, w, h, ..] if t == "dark" => (Theme::Dark, w, h),
        _ => {
            return Err(std::io::Error::other(
                "usage: frames <light|dark> <width> <height> [name] [open]",
            ))
        }
    };
    let size = |s: &str| s.parse::<u32>().map_err(std::io::Error::other);
    let person = Person::new(args.get(3).map_or("", String::as_str));
    let files = match args.get(4).map(String::as_str) {
        Some("open") => Files::Open,
        _ => Files::Closed,
    };
    let ground = "00000000-0000-4000-8000-000000000001";
    let dock = "00000000-0000-4000-8000-000000000002";
    let (dock_width, dock_height) = dock_size(&person);
    for frame in [
        open(ground, "Background", "null", (size(width)?, size(height)?)),
        commit(ground, &desk_html(theme, Motion::Full)),
        open(dock, "Panel", "\"Bottom\"", (dock_width, dock_height)),
        commit(dock, &dock_html(theme, &person, files)),
    ] {
        let length = u32::try_from(frame.len()).map_err(std::io::Error::other)?;
        let mut out = std::io::stdout().lock();
        out.write_all(&length.to_le_bytes())?;
        out.write_all(frame.as_bytes())?;
    }
    Ok(())
}

fn open(handle: &str, role: &str, edge: &str, (width, height): (u32, u32)) -> String {
    format!(
        "{{\"SurfaceOpen\":{{\"handle\":\"{handle}\",\"role\":\"{role}\",\
         \"title\":\"Kotton\",\"edge\":{edge},\"width\":{width},\"height\":{height}}}}}"
    )
}

/// The page behind its format byte, in the base64 the frame carries.
fn commit(handle: &str, html: &str) -> String {
    let patch: Vec<u8> = [1].into_iter().chain(html.bytes()).collect();
    format!(
        "{{\"SurfaceCommit\":{{\"handle\":\"{handle}\",\"patch\":\"{}\"}}}}",
        base64(&patch)
    )
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for digit in 0..4 {
            let value = bits >> (18 - 6 * digit) & 63;
            text.push(if digit > three.len() {
                '='
            } else {
                DIGITS[value as usize] as char
            });
        }
    }
    text
}
