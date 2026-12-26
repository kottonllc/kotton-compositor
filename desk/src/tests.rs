// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::BTreeSet;

use crate::dock::{Click, Dock};
use crate::tokens::{self, Theme};
use crate::view::{
    desk_html, dock_html, dock_size, files_rect, half_rect, Files, Motion, Person, Rect,
};

const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

/// Every page the desk can draw, with its theme.
fn pages() -> Vec<(Theme, String)> {
    THEMES
        .into_iter()
        .flat_map(|t| {
            [
                desk_html(t, Motion::Full),
                desk_html(t, Motion::Reduced),
                dock_html(t, &Person::new("Marisol"), Files::Open),
                dock_html(t, &Person::default(), Files::Closed),
            ]
            .map(|html| (t, html))
        })
        .collect()
}

/// The attributes in `html` that could draw something of their own: any on an element but
/// `class`, `id`, `role` and `aria-*`, and on the root also `lang`, `data-theme` and
/// `data-motion`.
fn attributes_refused(html: &str) -> Vec<&str> {
    let mut refused = Vec::new();
    for tag in html.split('<').skip(1) {
        let tag = tag.split('>').next().unwrap().trim_end_matches('/');
        if tag.starts_with(['/', '!']) {
            continue;
        }
        let (element, mut rest) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        loop {
            rest = rest.trim_start();
            if rest.is_empty() {
                break;
            }
            let end = rest
                .find(|c: char| c == '=' || c.is_whitespace())
                .unwrap_or(rest.len());
            let (name, after) = rest.split_at(end);
            let allowed = matches!(name, "class" | "id" | "role")
                || name.starts_with("aria-")
                || (element == "html" && matches!(name, "lang" | "data-theme" | "data-motion"));
            if !allowed {
                refused.push(name);
            }
            rest = match after.trim_start().strip_prefix('=') {
                None => after,
                Some(value) => match value.trim_start().strip_prefix('"') {
                    Some(quoted) => quoted.split_once('"').map_or("", |(_, next)| next),
                    None => value
                        .trim_start()
                        .split_once(char::is_whitespace)
                        .map_or("", |(_, next)| next),
                },
            };
        }
    }
    refused
}

#[test]
fn an_attribute_that_draws_is_refused() {
    let drawn = r##"<svg width="12" fill="#fff"></svg>"##;
    assert_eq!(attributes_refused(drawn), ["width", "fill"]);
}

/// **Every colour, length and size the pages draw with is one `tokens` names.** Outside the
/// tokens' own rule, and the folder the tokens draw, a declaration holds names of tokens, words of CSS from the list here,
/// and zero; no element has a style of its own, or in the body any attribute but those
/// [`attributes_refused`] lets by; and every name used is one of the tokens'.
#[test]
fn a_page_draws_with_the_tokens_and_no_value_of_its_own() {
    const WORDS: &[&str] = &[
        "0",
        "absolute",
        "border-box",
        "center",
        "column",
        "default",
        "flex",
        "hidden",
        "nowrap",
        "pointer",
        "relative",
        "solid",
    ];
    let mut used = BTreeSet::new();
    for (theme, html) in pages() {
        let tokens = tokens::css(theme);
        assert_eq!(html.matches(&tokens).count(), 1);
        let folder = tokens::folder(theme);
        let folders = usize::from(html.contains("class=\"dock\""));
        assert_eq!(html.matches(&folder).count(), folders);
        let html = html.replace(&tokens, "").replace(&folder, "");
        assert!(!html.contains("style="), "{html}");
        let root = &html[html.find("<html").unwrap()..html.find("<head").unwrap()];
        let body = &html[html.find("<body").unwrap()..];
        for part in [root, body] {
            assert_eq!(attributes_refused(part), [""; 0], "{html}");
        }
        for sheet in html.split("<style>").skip(1) {
            let sheet = sheet.split("</style>").next().unwrap();
            for rule in sheet.split('}').filter(|r| !r.trim().is_empty()) {
                let (_, body) = rule.split_once('{').unwrap();
                for declaration in body.split(';') {
                    let (_, value) = declaration.split_once(':').unwrap();
                    for word in value.split_whitespace() {
                        match word
                            .strip_prefix("var(--")
                            .and_then(|w| w.strip_suffix(')'))
                        {
                            Some(name) => {
                                assert!(tokens.contains(&format!("--{name}:")), "{name}");
                                used.insert(name.to_owned());
                            }
                            None => assert!(WORDS.contains(&word), "`{declaration}`"),
                        }
                    }
                }
            }
        }
    }
    for name in tokens::css(Theme::Light).split("--").skip(1) {
        let name = name.split(':').next().unwrap();
        assert!(
            used.contains(name),
            "--{name} is a token nothing draws with"
        );
    }
}

#[test]
fn a_page_says_its_theme_and_the_desk_says_when_motion_is_reduced() {
    for (theme, html) in pages() {
        assert!(html.contains(&format!("data-theme=\"{}\"", theme.attr())));
    }
    assert!(desk_html(Theme::Dark, Motion::Reduced).contains("data-motion=\"reduce\""));
    assert!(!desk_html(Theme::Dark, Motion::Full).contains("data-motion"));
}

#[test]
fn a_name_is_drawn_as_text_with_its_initial() {
    let html = dock_html(Theme::Light, &Person::new("  élan <b>\"&  "), Files::Closed);
    assert!(html.contains(">É</div>"), "{html}");
    assert!(html.contains(">élan &lt;b&gt;&quot;&amp;</div>"), "{html}");
    assert!(html.contains("aria-label=\"élan &lt;b&gt;&quot;&amp;, this computer\""));
}

#[test]
fn an_empty_name_draws_the_neutral_spot_in_a_narrower_dock() {
    let nobody = Person::new("  ");
    let html = dock_html(Theme::Light, &nobody, Files::Closed);
    assert!(html.contains("shoulders\"") && !html.contains("id=\"name\""));
    assert!(dock_size(&nobody).0 < dock_size(&Person::new("Jo")).0);
}

#[test]
fn a_long_name_is_cut_and_the_dock_stops_growing() {
    let long = Person::new(&"Wilhelmina ".repeat(6));
    assert!(dock_html(Theme::Light, &long, Files::Closed).contains("\u{2026}</div>"));
    let most = dock_size(&Person::default()).0 + tokens::GAP + tokens::NAME_MAX;
    assert!(dock_size(&long).0 <= most);
}

fn middle((x0, y0, x1, y1): Rect) -> (f32, f32) {
    ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0)
}

/// Files is between the switch and the person's spot, whoever the person is.
#[test]
fn files_is_left_of_the_persons_spot() {
    let (left, _, right, _) = files_rect();
    assert!(left > half_rect(Theme::Dark).2);
    assert!(right + tokens::GAP < dock_size(&Person::default()).0 - tokens::SPOT);
    for theme in THEMES {
        let html = dock_html(theme, &Person::new("Jo"), Files::Closed);
        let at = |id: &str| html.find(&format!("id=\"{id}\"")).unwrap();
        assert!(at("dark") < at("files") && at("files") < at("spot"));
        assert!(html.contains(">Files</div>"));
    }
}

/// A press and a release on Files ask for it, every time and in either theme, and change
/// nothing in the desk. One that starts or ends anywhere else does not.
#[test]
fn files_is_asked_for_when_it_is_pressed_and_let_go() {
    let files = middle(files_rect());
    let (light, dark) = (
        middle(half_rect(Theme::Light)),
        middle(half_rect(Theme::Dark)),
    );
    let (x0, y0, x1, y1) = files_rect();
    let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
    let mut dock = Dock::default();
    let mut click = |down: (f32, f32), up: (f32, f32)| {
        dock.press(down.0, down.1);
        let click = dock.release(up.0, up.1);
        assert_eq!(dock.release(up.0, up.1), None, "a release with no press");
        (click, dock.theme())
    };
    let opened = |theme| (Some(Click::OpenFiles), theme);
    assert_eq!(click(files, files), opened(Theme::Light));
    assert_eq!(click(files, files), opened(Theme::Light), "asked again");
    assert_eq!(click((x0, y0), (x1 - 1.0, y1 - 1.0)), opened(Theme::Light));
    for (down, up) in [
        (files, dark),
        (dark, files),
        (light, files),
        (files, (x0 - 1.0, y0)),
        (files, (x1, y0)),
        ((x0, y0 - 1.0), files),
        ((x0, y1), files),
    ] {
        assert_eq!(click(down, up), (None, Theme::Light), "{down:?} {up:?}");
    }
    assert_eq!(click(dark, dark), (Some(Click::Redraw), Theme::Dark));
    assert_eq!(click(files, files), opened(Theme::Dark));
}

/// Files is marked while a window of its own is open, one or many, and the dock is drawn again
/// only when that changes. The list does not say less of a window that is minimised.
#[test]
fn files_is_marked_while_it_has_a_window() {
    let mut dock = Dock::default();
    for (names, changed, files) in [
        (&[][..], false, Files::Closed),
        (&["Notes", "files"], false, Files::Closed),
        (&["Files"], true, Files::Open),
        (&["Files", "Notes", "Files"], false, Files::Open),
        (&["Notes"], true, Files::Closed),
    ] {
        assert_eq!(dock.windows(names.iter().copied()), changed, "{names:?}");
        assert_eq!(dock.files(), files, "{names:?}");
        let html = dock_html(dock.theme(), &Person::default(), files);
        let open = files == Files::Open;
        assert_eq!(html.contains("id=\"files-mark\""), open);
        assert_eq!(html.contains("aria-label=\"Files, open\""), open);
    }
}

/// `kuid` gives the dock the release of every press it had, at a position that can be outside
/// the dock. It ends the press and opens nothing, and so does a release with no press.
#[test]
fn a_release_outside_what_was_pressed_ends_the_press_and_opens_nothing() {
    let files = middle(files_rect());
    let mut dock = Dock::default();
    assert_eq!(dock.release(files.0, files.1), None, "only the release");
    for outside in [(-40.0, -300.0), (files.0, -1.0), (5000.0, files.1)] {
        dock.press(files.0, files.1);
        assert_eq!(dock.release(outside.0, outside.1), None);
        assert_eq!(dock.release(files.0, files.1), None, "the press is over");
    }
}

#[test]
fn the_theme_changes_when_the_other_half_is_pressed_and_let_go() {
    let (light, dark) = (
        middle(half_rect(Theme::Light)),
        middle(half_rect(Theme::Dark)),
    );
    let mut switch = Dock::default();
    assert_eq!(switch.theme(), Theme::Light, "a desk starts light");
    // A press, a release, and the theme after them.
    for (down, up, changed, after) in [
        (light, light, false, Theme::Light),
        (light, dark, false, Theme::Light),
        (dark, (1.0, 1.0), false, Theme::Light),
        (dark, dark, true, Theme::Dark),
        (dark, dark, false, Theme::Dark),
        (light, light, true, Theme::Light),
    ] {
        switch.press(down.0, down.1);
        assert_eq!(switch.release(up.0, up.1), changed.then_some(Click::Redraw));
        assert_eq!(switch.theme(), after);
    }
    assert_eq!(
        switch.release(dark.0, dark.1),
        None,
        "a release with no press"
    );
}
