// SPDX-License-Identifier: AGPL-3.0-or-later
//! Every colour, length and type size the desk draws with, for both themes.
//!
//! The pages name these as custom properties and write no value of their own. The renderer
//! resolves no custom property inside an SVG, so the one drawing the dock holds is made here
//! too, by [`folder`], with its values written out.

/// Which of the two palettes is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

impl Theme {
    /// The `data-theme` kuid reads off the desk's page to dress every window's frame.
    pub fn attr(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

/// One theme's colours.
pub struct Palette {
    /// Behind every window.
    pub ground: &'static str,
    /// The dock itself.
    pub dock: &'static str,
    /// The dock's outline.
    pub edge: &'static str,
    /// The lines between the switch, Files and the person's spot.
    pub rule: &'static str,
    /// The person's initial and name.
    pub ink: &'static str,
    /// The theme that is not drawn, and the person's ring.
    pub quiet: &'static str,
    /// Behind the theme that is drawn.
    pub chosen: &'static str,
    /// The word on it.
    pub chosen_ink: &'static str,
    /// The tile Files is drawn on.
    pub files: &'static str,
    /// The folder on it.
    pub files_ink: &'static str,
}

pub const LIGHT: Palette = Palette {
    ground: "#1F4A3F",
    dock: "#173A31",
    edge: "#173A31",
    rule: "#4E675D",
    ink: "#F3EFE2",
    quiet: "#C4D6CC",
    chosen: "#C4D6CC",
    chosen_ink: "#173A31",
    files: "#F6D55C",
    files_ink: "#1D1B16",
};

pub const DARK: Palette = Palette {
    ground: "#0E211C",
    dock: "#0A1915",
    edge: "#2A4A41",
    rule: "#444F48",
    ink: "#F3EFE2",
    quiet: "#C4D6CC",
    chosen: "#2A4A41",
    chosen_ink: "#F3EFE2",
    files: "#F6D55C",
    files_ink: "#1D1B16",
};

pub fn palette(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Light => &LIGHT,
        Theme::Dark => &DARK,
    }
}

/// The face kuid carries, and what stands in for a letter it lacks.
pub const FACE: &str = "\"Geist\", system-ui, sans-serif";

// Lengths, in logical pixels.

pub const DOCK_HEIGHT: u32 = 76;
/// kuid cuts the dock to `--panel-radius` in `ui/tokens.css`, so this is that number.
pub const DOCK_RADIUS: u32 = 14;
pub const DOCK_PAD: u32 = 12;
/// Between the things in the dock.
pub const GAP: u32 = 12;
/// An outline, and the line between two things.
pub const HAIR: u32 = 1;
pub const RULE_HEIGHT: u32 = 36;

/// One half of the switch: a theme's word and the ground behind it.
pub const HALF_WIDTH: u32 = 60;
pub const HALF_HEIGHT: u32 = 32;
pub const HALF_RADIUS: u32 = 16;

/// An app's tile, and the word beside it.
pub const TILE: u32 = 52;
pub const TILE_RADIUS: u32 = 14;
/// The room for the word Files at [`NAME_SIZE`].
pub const FILES_WORD: u32 = 32;
/// The ring that says the pointer is on something a click acts on: round Files' tile, and
/// inside the half of the switch that is not chosen.
pub const RING: u32 = 2;
/// The dot under the tile while Files is open: its size, and where it is from the tile's own
/// top left corner.
pub const MARK: u32 = 4;
pub const MARK_RADIUS: u32 = 2;
pub const MARK_LEFT: u32 = (TILE - MARK) / 2;
pub const MARK_TOP: u32 = TILE + 4;
/// The folder on the tile, and its line in the drawing's own units, 24 to a side.
pub const FOLDER: u32 = 26;
pub const FOLDER_LINE: f32 = 1.6;

pub const SPOT: u32 = 52;
pub const SPOT_RADIUS: u32 = 26;
pub const SPOT_RING: f32 = 1.5;
/// The most a name takes, so that the dock fits the smallest window kuid opens. A longer one
/// is cut short.
pub const NAME_MAX: u32 = 160;
/// The figure in the spot of somebody with no name.
pub const HEAD: u32 = 12;
pub const HEAD_RADIUS: u32 = 6;
pub const SHOULDERS_WIDTH: u32 = 22;
pub const SHOULDERS_HEIGHT: u32 = 10;
pub const SHOULDERS_RADIUS: u32 = 10;
pub const FIGURE_GAP: u32 = 3;

pub const WORD_SIZE: u32 = 13;
pub const NAME_SIZE: u32 = 14;
pub const INITIAL_SIZE: u32 = 18;
pub const NAME_WEIGHT: u32 = 600;
pub const INITIAL_WEIGHT: u32 = 700;

/// The folder on Files' tile.
pub fn folder(theme: Theme) -> String {
    format!(
        "<svg aria-hidden=\"true\" width=\"{FOLDER}\" height=\"{FOLDER}\" viewBox=\"0 0 24 24\" \
         fill=\"none\" stroke=\"{}\" stroke-width=\"{FOLDER_LINE}\" stroke-linecap=\"round\" \
         stroke-linejoin=\"round\"><path d=\"M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 \
         1-2 2H5a2 2 0 0 1-2-2z\"/></svg>",
        palette(theme).files_ink
    )
}

/// The custom properties for one theme, as one `:root` rule.
pub fn css(theme: Theme) -> String {
    let p = palette(theme);
    let mut out = String::from(":root{");
    for (name, value) in [
        ("ground", p.ground),
        ("dock", p.dock),
        ("edge", p.edge),
        ("rule", p.rule),
        ("ink", p.ink),
        ("quiet", p.quiet),
        ("chosen", p.chosen),
        ("chosen-ink", p.chosen_ink),
        ("files", p.files),
        ("face", FACE),
        ("whole", "100%"),
    ] {
        out.push_str(&format!("--{name}:{value};"));
    }
    for (name, px) in [
        ("dock-radius", DOCK_RADIUS as f32),
        ("dock-pad", DOCK_PAD as f32),
        ("gap", GAP as f32),
        ("hair", HAIR as f32),
        ("rule-height", RULE_HEIGHT as f32),
        ("half-width", HALF_WIDTH as f32),
        ("half-height", HALF_HEIGHT as f32),
        ("half-radius", HALF_RADIUS as f32),
        ("tile", TILE as f32),
        ("tile-radius", TILE_RADIUS as f32),
        ("ring", RING as f32),
        ("mark", MARK as f32),
        ("mark-radius", MARK_RADIUS as f32),
        ("mark-left", MARK_LEFT as f32),
        ("mark-top", MARK_TOP as f32),
        ("files-word", FILES_WORD as f32),
        ("spot", SPOT as f32),
        ("spot-radius", SPOT_RADIUS as f32),
        ("spot-ring", SPOT_RING),
        ("head", HEAD as f32),
        ("head-radius", HEAD_RADIUS as f32),
        ("shoulders-width", SHOULDERS_WIDTH as f32),
        ("shoulders-height", SHOULDERS_HEIGHT as f32),
        ("shoulders-radius", SHOULDERS_RADIUS as f32),
        ("figure-gap", FIGURE_GAP as f32),
        ("word-size", WORD_SIZE as f32),
        ("name-size", NAME_SIZE as f32),
        ("initial-size", INITIAL_SIZE as f32),
    ] {
        out.push_str(&format!("--{name}:{px}px;"));
    }
    for (name, weight) in [
        ("name-weight", NAME_WEIGHT),
        ("initial-weight", INITIAL_WEIGHT),
    ] {
        out.push_str(&format!("--{name}:{weight};"));
    }
    out.push('}');
    out
}
