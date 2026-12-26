// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desk's pages, drawn by the renderer that draws them on a screen.
//!
//! The desk is a guest in `desk/`, and kuid ships none of it: these tests read its two files
//! of plain functions by path, so a page is held in pixels without a daemon or a component.

#[path = "../../desk/src/tokens.rs"]
#[allow(dead_code)]
mod tokens;
#[path = "../../desk/src/view.rs"]
mod view;

use blitz_dom::BaseDocument;
use tokens::Theme;
use view::{desk_html, dock_html, dock_size, files_rect, half_rect, Files, Motion, Person};

const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

fn laid_out(person: &Person, theme: Theme) -> Box<dyn blitz_dom::Document> {
    let mut doc = crate::document_at(
        &dock_html(theme, person, Files::Closed),
        dock_size(person),
        1.0,
    );
    doc.inner_mut().resolve(0.0);
    doc
}

/// Where element `id` is: left, top, right, bottom.
fn rect(doc: &BaseDocument, id: &str) -> (f32, f32, f32, f32) {
    let node = doc.query_selector(&format!("#{id}")).unwrap().unwrap();
    let node = doc.get_node(node).unwrap();
    let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
    (at.x, at.y, at.x + size.width, at.y + size.height)
}

/// A page as pixels, and the size it was drawn at.
struct Picture(Vec<u8>, (u32, u32));

impl Picture {
    fn of(html: &str, size: (u32, u32)) -> Self {
        Self(crate::through_blitz::render_at(html, size.0, size.1), size)
    }

    fn at(&self, x: u32, y: u32) -> String {
        let i = ((y * self.1 .0 + x) * 4) as usize;
        let p = &self.0[i..i + 3];
        format!("#{:02X}{:02X}{:02X}", p[0], p[1], p[2])
    }

    /// Whether a pixel is `colour`, to within a sixteenth of the way from black to white.
    fn near(&self, x: u32, y: u32, colour: &str) -> bool {
        let part = |s: &str, n: usize| u8::from_str_radix(&s[2 * n + 1..2 * n + 3], 16).unwrap();
        let drawn = self.at(x, y);
        (0..3).all(|n| part(&drawn, n).abs_diff(part(colour, n)) < 16)
    }

    /// How many pixels between two corners are exactly `colour`.
    fn count(&self, colour: &str, (x0, y0, x1, y1): (f32, f32, f32, f32)) -> usize {
        (y0 as u32..y1 as u32)
            .flat_map(|y| (x0 as u32..x1 as u32).map(move |x| (x, y)))
            .filter(|&(x, y)| self.at(x, y) == colour)
            .count()
    }
}

/// **The ground is one colour from corner to corner, in each theme**, and the page says to
/// kuid which theme and which motion that is.
#[test]
fn the_ground_is_drawn_in_each_theme() {
    for (theme, read) in THEMES
        .into_iter()
        .zip([crate::Theme::Light, crate::Theme::Dark])
    {
        let html = desk_html(theme, Motion::Reduced);
        let ground = Picture::of(&html, (320, 200));
        for (x, y) in [(0, 0), (160, 100), (319, 199)] {
            assert_eq!(ground.at(x, y), tokens::palette(theme).ground);
        }
        // kuid's own ground is the desk's, so the desk opens in the colour it had.
        let own = Picture::of(&crate::ground_html(read, crate::Contrast::Standard), (9, 9));
        assert_eq!(own.at(4, 4), ground.at(4, 4));
        let doc = crate::document_at(&html, (320, 200), 1.0);
        assert_eq!(crate::theme_of(&doc.inner()), read);
        assert_eq!(crate::motion_of(&doc.inner()), crate::Motion::Reduced);
    }
}

/// **The dock, the drawn theme's half of the switch, the ring and the initial are each in
/// their own colour**, in both themes, for a person with a name and for one with none.
#[test]
fn the_dock_and_the_persons_spot_are_drawn_in_each_theme() {
    for theme in THEMES {
        let p = tokens::palette(theme);
        for person in [Person::new("Marisol"), Person::default()] {
            let doc = laid_out(&person, theme);
            let dock = Picture::of(
                &dock_html(theme, &person, Files::Closed),
                dock_size(&person),
            );
            let (w, h) = dock.1;
            for (x, y) in [(w / 2, 4), (w - 6, h / 2), (6, h / 2)] {
                assert_eq!(dock.at(x, y), p.dock, "{x}, {y}");
            }
            assert_eq!(dock.at(w / 2, 0), p.edge);
            for half in THEMES {
                let (x0, _, _, y1) = half_rect(half);
                let on = if half == theme { p.chosen } else { p.dock };
                assert_eq!(dock.at(x0 + tokens::HALF_WIDTH / 2, y1 - 4), on);
            }
            let spot = rect(&doc.inner(), "spot");
            let middle = (spot.0 + tokens::SPOT as f32 / 2.0) as u32;
            // The ring is a curve, so its pixels are mixed with a little of what is beside it.
            assert!(dock.near(middle, spot.1 as u32, p.quiet), "the ring");
            assert_eq!(dock.at(middle, spot.1 as u32 + 6), p.dock, "inside it");
            let inside = (spot.0 + 8.0, spot.1 + 8.0, spot.2 - 8.0, spot.3 - 8.0);
            let (initial, figure) = (dock.count(p.ink, inside), dock.count(p.quiet, inside));
            if person == Person::default() {
                assert!(initial == 0 && figure > 200, "{initial} {figure}");
            } else {
                assert!(initial > 20 && figure == 0, "{initial} {figure}");
                assert!(dock.count(p.ink, rect(&doc.inner(), "name")) > 40);
            }
        }
    }
}

/// **Files is a dark folder on a tile of its own colour, with its word beside it**, in both
/// themes, and nothing of it is outside where the desk reads a press on it.
#[test]
fn files_is_drawn_where_the_desk_reads_a_press() {
    let person = Person::new("Marisol");
    let (x0, y0, x1, y1) = files_rect();
    let files = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
    for theme in THEMES {
        let p = tokens::palette(theme);
        let doc = laid_out(&person, theme);
        let doc = doc.inner();
        assert_eq!(rect(&doc, "files"), files);
        let tile = rect(&doc, "files-tile");
        assert_eq!((tile.0, tile.1, tile.3), (files.0, files.1, files.3));
        assert!(files.2 < rect(&doc, "spot").0);

        let dock = Picture::of(
            &dock_html(theme, &person, Files::Closed),
            dock_size(&person),
        );
        let middle = (x0 + tokens::TILE / 2, y0 + tokens::TILE / 2);
        assert_eq!(dock.at(middle.0, y0 + 4), p.files, "the tile");
        assert_eq!(dock.at(middle.0, middle.1), p.files, "inside the folder");
        assert_eq!(dock.at(x0, y0), p.dock, "the tile's corner is round");
        assert!(dock.count(p.files_ink, tile) > 40, "the folder");
        let word = rect(&doc, "files-word");
        let inked = dock.count(p.ink, word);
        assert!(inked > 20, "the word: {inked}");
        // The word ends inside its room, and the gap after it is the dock's own.
        let after = (word.2, word.1, word.2 + tokens::GAP as f32, word.3);
        let room = ((after.2 - after.0) as usize) * ((after.3 as u32 - after.1 as u32) as usize);
        assert_eq!(dock.count(p.dock, after), room);
    }
}

/// **What is under the pointer is lit, and nothing else is**: the ring round Files' tile from
/// anywhere on Files, and a ring inside the half that a click would choose. **A dot under the
/// tile says that Files is open**, lit or not, in both themes.
#[test]
fn the_dock_lights_what_is_under_the_pointer_and_marks_files_while_it_is_open() {
    let person = Person::default();
    let size = dock_size(&person);
    let (x0, y0, x1, y1) = files_rect();
    let on_ring = (x0 + tokens::TILE / 2, y0 - 1);
    let on_mark = (x0 + tokens::TILE / 2, y0 + tokens::MARK_TOP + 2);
    for (theme, other) in [(Theme::Light, Theme::Dark), (Theme::Dark, Theme::Light)] {
        let p = tokens::palette(theme);
        let middle = |of| {
            let (x0, y0, x1, y1) = half_rect(of);
            (((x0 + x1) / 2) as f32, ((y0 + y1) / 2) as f32)
        };
        let foot = |of| {
            (
                half_rect(of).0 + tokens::HALF_WIDTH / 2,
                half_rect(of).3 - 1,
            )
        };
        for (files, mark) in [(Files::Closed, p.dock), (Files::Open, p.ink)] {
            let html = dock_html(theme, &person, files);
            let word = ((x1 - 4) as f32, (y0 + 4) as f32);
            let tile = ((x0 + 9) as f32, (y1 - 9) as f32);
            for (pointer, ring, half) in [
                (None, p.dock, p.dock),
                (Some((3.0, 3.0)), p.dock, p.dock),
                (Some(tile), p.quiet, p.dock),
                (Some(word), p.quiet, p.dock),
                (Some(middle(other)), p.dock, p.quiet),
                (Some(middle(theme)), p.dock, p.dock),
            ] {
                let mut doc = crate::document_at(&html, size, 1.0);
                doc.inner_mut().resolve(0.0);
                if let Some((x, y)) = pointer {
                    crate::drawn::hover(&mut doc.inner_mut(), x, y);
                }
                doc.inner_mut().resolve(0.0);
                let dock = Picture(crate::through_blitz::pixels(&mut *doc, size), size);
                assert_eq!(dock.at(on_ring.0, on_ring.1), ring, "{pointer:?}");
                assert_eq!(dock.at(on_mark.0, on_mark.1), mark, "{pointer:?}");
                let at = foot(other);
                assert_eq!(dock.at(at.0, at.1), half, "{pointer:?}");
                let at = foot(theme);
                assert_eq!(dock.at(at.0, at.1), p.chosen, "{pointer:?}");
            }
        }
    }
}

/// **The widest dock fits the smallest window**, so no name pushes a part of it off.
#[test]
fn the_widest_dock_fits_the_smallest_window() {
    let widest = tokens::GAP + tokens::NAME_MAX + dock_size(&Person::default()).0;
    assert!(widest <= crate::MIN_WINDOW.0, "{widest}");
}

/// **A press reaches the half a person sees**: the desk works out from its tokens where each
/// half is, and that is where the renderer puts it.
#[test]
fn each_half_of_the_switch_is_where_the_desk_reads_a_press() {
    let doc = laid_out(&Person::new("Marisol"), Theme::Light);
    for theme in THEMES {
        let (x0, y0, x1, y1) = half_rect(theme);
        let drawn = rect(&doc.inner(), theme.attr());
        assert_eq!(drawn, (x0 as f32, y0 as f32, x1 as f32, y1 as f32));
    }
}

/// **The dock ends where its name ends.** It asks for its width before anything is measured,
/// so every name fits with the padding kept, and with little more than it.
#[test]
fn the_dock_is_as_wide_as_what_it_holds() {
    let long = "Wilhelmina ".repeat(6);
    let names = [
        "Jo",
        "Sam",
        "Lili",
        "Marisol",
        "WILLIAM",
        "Mary-Ann",
        "Zoë Ångström",
        "Amanda Woodhouse",
        &long,
    ];
    for name in names {
        let (spare, drawn) = spare_after(name);
        assert!(spare >= 0.0, "{name} runs {} past its place", -spare);
        assert!(spare <= 4.0 + 0.2 * drawn, "{name} leaves {spare}");
    }
}

/// A name in a script the fonts kuid ships do not hold is drawn with whatever the machine
/// has, or with none, so only its fitting is held: how much is left over is the machine's.
#[test]
fn a_name_the_shipped_fonts_do_not_hold_still_fits() {
    let (spare, _) = spare_after("明日香");
    assert!(spare >= 0.0, "the name runs {} past its place", -spare);
}

/// What is left between a drawn name and the dock's inner edge, and the name's drawn width.
fn spare_after(name: &str) -> (f32, f32) {
    let person = Person::new(name);
    let doc = laid_out(&person, Theme::Light);
    let (x0, _, x1, _) = rect(&doc.inner(), "name");
    let inner = (dock_size(&person).0 - tokens::HAIR - tokens::DOCK_PAD) as f32;
    (inner - x1, x1 - x0)
}

/// The desk draws its dock's outline round the corner kuid cuts it to.
#[test]
fn the_docks_corner_is_the_one_kuid_cuts() {
    assert_eq!(crate::panel_decor().radius, f64::from(tokens::DOCK_RADIUS));
}
