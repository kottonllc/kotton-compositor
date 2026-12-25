// SPDX-License-Identifier: AGPL-3.0-or-later
use std::collections::BTreeSet;

use crate::switch::Switch;
use crate::tokens::{self, Theme};
use crate::view::{desk_html, dock_html, dock_size, half_rect, Motion, Person};

const THEMES: [Theme; 2] = [Theme::Light, Theme::Dark];

/// Every page the desk can draw, with its theme.
fn pages() -> Vec<(Theme, String)> {
    THEMES
        .into_iter()
        .flat_map(|t| {
            [
                desk_html(t, Motion::Full),
                desk_html(t, Motion::Reduced),
                dock_html(t, &Person::new("Marisol")),
                dock_html(t, &Person::default()),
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
/// tokens' own rule, a declaration holds names of tokens, words of CSS from the list here,
/// and zero; no element has a style of its own, or in the body any attribute but those
/// [`attributes_refused`] lets by; and every name used is one of the tokens'.
#[test]
fn a_page_draws_with_the_tokens_and_no_value_of_its_own() {
    const WORDS: &[&str] = &[
        "0",
        "border-box",
        "center",
        "column",
        "default",
        "flex",
        "hidden",
        "nowrap",
        "pointer",
        "solid",
    ];
    let mut used = BTreeSet::new();
    for (theme, html) in pages() {
        let tokens = tokens::css(theme);
        assert_eq!(html.matches(&tokens).count(), 1);
        let html = html.replace(&tokens, "");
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
    let html = dock_html(Theme::Light, &Person::new("  élan <b>\"&  "));
    assert!(html.contains(">É</div>"), "{html}");
    assert!(html.contains(">élan &lt;b&gt;&quot;&amp;</div>"), "{html}");
    assert!(html.contains("aria-label=\"élan &lt;b&gt;&quot;&amp;, this computer\""));
}

#[test]
fn an_empty_name_draws_the_neutral_spot_in_a_narrower_dock() {
    let nobody = Person::new("  ");
    let html = dock_html(Theme::Light, &nobody);
    assert!(html.contains("shoulders\"") && !html.contains("id=\"name\""));
    assert!(dock_size(&nobody).0 < dock_size(&Person::new("Jo")).0);
}

#[test]
fn a_long_name_is_cut_and_the_dock_stops_growing() {
    let long = Person::new(&"Wilhelmina ".repeat(6));
    assert!(dock_html(Theme::Light, &long).contains("\u{2026}</div>"));
    let most = dock_size(&Person::default()).0 + tokens::GAP + tokens::NAME_MAX;
    assert!(dock_size(&long).0 <= most);
}

#[test]
fn the_theme_changes_when_the_other_half_is_pressed_and_let_go() {
    let middle = |t| {
        let (x0, y0, x1, y1) = half_rect(t);
        ((x0 + x1) as f32 / 2.0, (y0 + y1) as f32 / 2.0)
    };
    let (light, dark) = (middle(Theme::Light), middle(Theme::Dark));
    let mut switch = Switch::default();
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
        assert_eq!(switch.release(up.0, up.1), changed);
        assert_eq!(switch.theme(), after);
    }
    assert!(!switch.release(dark.0, dark.1), "a release with no press");
}
