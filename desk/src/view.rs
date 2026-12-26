// SPDX-License-Identifier: AGPL-3.0-or-later
//! The two pages the desk draws, as functions of what they show.

use super::tokens::{self, Theme};

/// Whether windows move as they open and close. kuid reads it off the desk's page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Full,
    Reduced,
}

/// Whether Files has a window, minimised or not.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Files {
    #[default]
    Closed,
    Open,
}

/// Whose desk it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    /// What this device calls them. Empty when it has no name for them.
    name: String,
}

impl Person {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.trim().to_owned(),
        }
    }

    fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map_or_else(String::new, |c| c.to_uppercase().collect())
    }

    /// The name as the dock draws it, cut short where it would run past
    /// [`tokens::NAME_MAX`].
    fn shown(&self) -> String {
        if width_of(&self.name) <= tokens::NAME_MAX as f32 {
            return self.name.clone();
        }
        let mut cut = String::new();
        for c in self.name.chars() {
            if width_of(&format!("{cut}{c}\u{2026}")) > tokens::NAME_MAX as f32 {
                break;
            }
            cut.push(c);
        }
        format!("{}\u{2026}", cut.trim_end())
    }
}

/// About how wide a name is drawn, a little over rather than under. An app cannot measure
/// text, and the dock has to ask for its width before it is drawn.
fn width_of(name: &str) -> f32 {
    let ems: f32 = name
        .chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | 'I' | '.' | ',' | '\'' | ' ' => 0.29,
            'f' | 'r' | 't' | '-' => 0.42,
            'm' | 'w' | 'M' | 'W' | '\u{2026}' => 0.95,
            'A'..='Z' => 0.74,
            _ if c.is_ascii() => 0.62,
            '\u{c0}'..='\u{24f}' => 0.76,
            // A script the face may not carry: room for a full square each.
            _ => 1.0,
        })
        .sum();
    ems * tokens::NAME_SIZE as f32
}

/// The size of dock to ask for, so that it ends where what it holds ends.
pub fn dock_size(person: &Person) -> (u32, u32) {
    use tokens::{DOCK_HEIGHT, DOCK_PAD, GAP, HAIR, SPOT};
    let name = match person.name.is_empty() {
        true => 0,
        false => GAP + width_of(&person.shown()).ceil() as u32,
    };
    let (_, _, files_end, _) = files_rect();
    // A rule is a hair wide, and so is the dock's outline.
    let width = files_end + GAP + HAIR + GAP + SPOT + name + DOCK_PAD + HAIR;
    (width, DOCK_HEIGHT)
}

/// A part of the dock: left, top, right, bottom.
pub type Rect = (u32, u32, u32, u32);

/// Where the half of the switch for `theme` is in the dock.
pub fn half_rect(theme: Theme) -> Rect {
    use tokens::{DOCK_HEIGHT, DOCK_PAD, HAIR, HALF_HEIGHT, HALF_WIDTH};
    let n = match theme {
        Theme::Light => 0,
        Theme::Dark => 1,
    };
    let (x, y) = (
        HAIR + DOCK_PAD + n * HALF_WIDTH,
        (DOCK_HEIGHT - HALF_HEIGHT) / 2,
    );
    (x, y, x + HALF_WIDTH, y + HALF_HEIGHT)
}

/// Where Files is in the dock: its tile, and the word beside it.
pub fn files_rect() -> Rect {
    use tokens::{DOCK_HEIGHT, FILES_WORD, GAP, HAIR, TILE};
    let (_, _, switch_end, _) = half_rect(Theme::Dark);
    let (x, y) = (switch_end + GAP + HAIR + GAP, (DOCK_HEIGHT - TILE) / 2);
    (x, y, x + TILE + GAP + FILES_WORD, y + TILE)
}

/// The page behind every window.
pub fn desk_html(theme: Theme, motion: Motion) -> String {
    let motion = match motion {
        Motion::Full => "",
        Motion::Reduced => " data-motion=\"reduce\"",
    };
    page(theme, motion, "html,body{background:var(--ground)}", "")
}

/// The dock: the switch between light and dark, Files, and the person's spot.
pub fn dock_html(theme: Theme, person: &Person, files: Files) -> String {
    let half = |of: Theme, word: &str| {
        let on = of == theme;
        format!(
            "<div class=\"half{}\" id=\"{}\" role=\"radio\" aria-checked=\"{on}\">{word}</div>",
            if on { " on" } else { "" },
            of.attr(),
        )
    };
    let spot = if person.name.is_empty() {
        "<div class=\"person\" role=\"img\" aria-label=\"This computer\">\
         <div class=\"spot\" id=\"spot\"><div class=\"head\"></div>\
         <div class=\"shoulders\"></div></div></div>"
            .to_owned()
    } else {
        format!(
            "<div class=\"person\" role=\"img\" aria-label=\"{}, this computer\">\
             <div class=\"spot\" id=\"spot\">{}</div><div class=\"name\" id=\"name\">{}</div></div>",
            escaped(&person.name),
            escaped(&person.initial()),
            escaped(&person.shown()),
        )
    };
    let (label, mark) = match files {
        Files::Closed => ("Files", ""),
        Files::Open => (
            "Files, open",
            "<div class=\"mark\" id=\"files-mark\"></div>",
        ),
    };
    let body = format!(
        "<div class=\"dock\"><div class=\"switch\" role=\"radiogroup\" aria-label=\"Theme\">\
         {}{}</div><div class=\"rule\"></div>\
         <div class=\"app\" id=\"files\" role=\"button\" aria-label=\"{label}\">\
         <div class=\"tile\" id=\"files-tile\">{}</div>\
         <div class=\"name\" id=\"files-word\">Files</div>{mark}</div>\
         <div class=\"rule\"></div>{spot}</div>",
        half(Theme::Light, "Light"),
        half(Theme::Dark, "Dark"),
        tokens::folder(theme),
    );
    page(theme, "", DOCK_CSS, &body)
}

const PAGE_CSS: &str = "html,body{margin:0;width:var(--whole);height:var(--whole)}";

const DOCK_CSS: &str = "\
html,body{background:var(--dock);overflow:hidden}
.dock{box-sizing:border-box;width:var(--whole);height:var(--whole);padding:0 var(--dock-pad);\
display:flex;align-items:center;gap:var(--gap);\
border:var(--hair) solid var(--edge);border-radius:var(--dock-radius);\
font-family:var(--face);white-space:nowrap}
.switch{display:flex;flex-shrink:0}
.half{box-sizing:border-box;width:var(--half-width);height:var(--half-height);border-radius:var(--half-radius);\
display:flex;align-items:center;justify-content:center;cursor:pointer;\
font-size:var(--word-size);font-weight:var(--name-weight);color:var(--quiet)}
.half:hover{border:var(--ring) solid var(--quiet)}
.on{background:var(--chosen);color:var(--chosen-ink);cursor:default}
.on:hover{border:0}
.rule{flex-shrink:0;width:var(--hair);height:var(--rule-height);background:var(--rule)}
.app{position:relative;display:flex;align-items:center;gap:var(--gap);flex-shrink:0;cursor:pointer}
.app .name{width:var(--files-word)}
.tile{flex-shrink:0;width:var(--tile);height:var(--tile);border-radius:var(--tile-radius);\
background:var(--files);display:flex;align-items:center;justify-content:center}
.app:hover .tile{box-shadow:0 0 0 var(--ring) var(--quiet)}
.mark{position:absolute;left:var(--mark-left);top:var(--mark-top);\
width:var(--mark);height:var(--mark);border-radius:var(--mark-radius);background:var(--ink)}
.person{display:flex;align-items:center;gap:var(--gap);cursor:default}
.spot{box-sizing:border-box;flex-shrink:0;width:var(--spot);height:var(--spot);\
border:var(--spot-ring) solid var(--quiet);border-radius:var(--spot-radius);\
display:flex;flex-direction:column;align-items:center;justify-content:center;\
gap:var(--figure-gap);\
font-size:var(--initial-size);font-weight:var(--initial-weight);color:var(--ink)}
.head{width:var(--head);height:var(--head);border-radius:var(--head-radius);\
background:var(--quiet)}
.shoulders{width:var(--shoulders-width);height:var(--shoulders-height);\
border-radius:var(--shoulders-radius) var(--shoulders-radius) 0 0;background:var(--quiet)}
.name{font-size:var(--name-size);font-weight:var(--name-weight);color:var(--ink)}
";

fn page(theme: Theme, attrs: &str, css: &str, body: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\" data-theme=\"{}\"{attrs}><head><meta charset=\"utf-8\">\
         <style>{}</style><style>{PAGE_CSS}\n{css}</style></head><body>{body}</body></html>",
        theme.attr(),
        tokens::css(theme),
    )
}

/// `text` as a page can hold it, in an element or a quoted attribute.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}
