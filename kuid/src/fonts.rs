// SPDX-License-Identifier: AGPL-3.0-or-later
//! The faces the shell is set in, carried by the build and handed to every document.
//!
//! **A font is bytes the renderer parses**, so kuid parses the two it was built with rather
//! than whatever the host has installed under the same name. Geist and Geist Mono are
//! Vercel's, under the SIL Open Font License 1.1; the files, their licence and their pins sit
//! in `ui/fonts/` (`DEC-0089`: material written by others keeps its own terms, stated
//! beside it).
//!
//! **One door.** blitz's own font context is `pub(crate)`; the public route is
//! `DocumentConfig.font_ctx`, and every `HtmlDocument::from_html` in this crate goes through
//! [`config`], production and test alike. A context supplied that way replaces blitz's
//! default one entirely, and the default is the only place blitz registers its
//! `BULLET_FONT` — so [`context`] registers it too, or every list bullet is lost.
//!
//! **The honest limit.** The collection keeps the machine's fonts behind the two registered
//! ones, as blitz's default does: a family registered here is found before a system family
//! of the same name (fontique looks in its own names first), so the Geist that is drawn is
//! always this file; but a glyph Geist lacks — a script it does not cover, an emoji — still
//! falls back to what the host has, through the system stack `--font-sans` keeps after it.
//!
//! The shell's raster tests (`settings_raster.rs`) register the same three faces from the
//! same files, so the panes they hold to their boards are laid out in the face kuid draws.
//! A guest crate cannot depend on this one (`DEC-0041`), so that is a second registration of
//! one list of files, and each side has a test that reads the resolved family back.

use std::sync::{Arc, OnceLock};

use blitz_dom::{DocumentConfig, FontContext};
use peniko::Blob;

/// Geist, variable in weight: the face `--font-sans` names first.
pub const GEIST: &[u8] = include_bytes!("../../ui/fonts/Geist-Variable.ttf");

/// Geist Mono, variable in weight: the face `--font-mono-stack` names first.
pub const GEIST_MONO: &[u8] = include_bytes!("../../ui/fonts/GeistMono-Variable.ttf");

/// The font context every kuid document is made with, built once and cloned per document.
///
/// A clone shares the registered blobs (`Blob` is an `Arc`), so the files are parsed into the
/// collection once per process.
pub fn context() -> FontContext {
    static CONTEXT: OnceLock<FontContext> = OnceLock::new();
    CONTEXT
        .get_or_init(|| {
            let mut ctx = FontContext::new();
            for face in [GEIST, GEIST_MONO, blitz_dom::BULLET_FONT] {
                ctx.collection
                    .register_fonts(Blob::new(Arc::new(face)), None);
            }
            ctx
        })
        .clone()
}

/// A `DocumentConfig` carrying [`context`] and blitz's defaults for everything else. Every
/// document kuid makes starts here; a caller that sets a viewport writes
/// `DocumentConfig { viewport, ..fonts::config() }`.
pub fn config() -> DocumentConfig {
    DocumentConfig {
        font_ctx: Some(context()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blitz_dom::Document as _;
    use blitz_html::HtmlDocument;

    /// The glyph a document's list bullet resolves to, and the bytes of the face it came
    /// from, read out of the laid-out marker.
    ///
    /// `list-style-type: disc` is drawn by blitz from a text layout it builds for the marker
    /// in the family `Bullet, monospace, sans-serif`, which only `BULLET_FONT` supplies; the
    /// marker's glyph run names the font that answered.
    fn bullet_glyph(config: DocumentConfig) -> (u32, Vec<u8>) {
        let mut doc = HtmlDocument::from_html(
            "<html><body style=\"margin:0\"><ul><li>one</li></ul></body></html>",
            config,
        );
        doc.inner_mut().viewport_mut().window_size = (400, 200);
        doc.resolve(0.0);
        let inner = doc.inner();
        let mut stack = vec![inner.root_node().id];
        let mut marker = None;
        while let Some(id) = stack.pop() {
            let Some(node) = inner.get_node(id) else {
                continue;
            };
            if let Some(m) = node
                .element_data()
                .and_then(|e| e.list_item_data.as_deref())
            {
                marker = Some(m);
                break;
            }
            stack.extend(node.children.iter().copied());
        }
        let marker = marker.expect("the <li> carries list-item data");
        let blitz_dom::node::ListItemLayoutPosition::Outside(layout) = &marker.position else {
            panic!("a disc marker sits outside the list item by default");
        };
        let line = layout.lines().next().expect("the marker has a line");
        let run = line.runs().next().expect("the marker's line has a run");
        let glyph = run
            .clusters()
            .flat_map(|c| c.glyphs().collect::<Vec<_>>())
            .next()
            .expect("the run has a glyph")
            .id;
        (glyph, run.font().data.data().to_vec())
    }

    #[test]
    fn a_supplied_context_resolves_the_bullet_blitz_would() {
        let default = bullet_glyph(DocumentConfig::default());
        let ours = bullet_glyph(config());
        assert_eq!(
            default.1,
            blitz_dom::BULLET_FONT,
            "blitz's default draws its bullet from BULLET_FONT"
        );
        assert!(
            default.0 == ours.0 && default.1 == ours.1,
            "the bullet in a document made with fonts::config() is not the glyph blitz's default \
             context draws — BULLET_FONT is not registered in fonts::context()"
        );
    }

    /// The bytes of the face the first line of text in `html` was shaped from.
    fn text_face(html: &str) -> Vec<u8> {
        let mut doc = HtmlDocument::from_html(html, config());
        doc.inner_mut().viewport_mut().window_size = (400, 200);
        doc.resolve(0.0);
        let inner = doc.inner();
        let mut stack = vec![inner.root_node().id];
        while let Some(id) = stack.pop() {
            let Some(node) = inner.get_node(id) else {
                continue;
            };
            let run = node
                .element_data()
                .and_then(|e| e.inline_layout_data.as_ref())
                .and_then(|t| t.layout.lines().next())
                .and_then(|l| l.runs().next());
            if let Some(run) = run {
                return run.font().data.data().to_vec();
            }
            stack.extend(node.children.iter().rev().copied());
        }
        panic!("no text was laid out");
    }

    /// What kuid's own documents draw a word in, when the page asks for the two families
    /// by the names `--font-sans` and `--font-mono-stack` open with: this crate's files,
    /// not a host face and not a fallback.
    #[test]
    fn a_kuid_document_sets_geist_and_geist_mono_from_the_embedded_files() {
        let geist = text_face(
            "<html><body><p style=\"font-family: 'Geist', sans-serif\">Reach</p></body></html>",
        );
        let mono = text_face("<html><body><p style=\"font-family: 'Geist Mono', monospace\">did:key</p></body></html>");
        assert!(
            geist == GEIST,
            "text asked for in Geist was not shaped from ui/fonts/Geist-Variable.ttf"
        );
        assert!(
            mono == GEIST_MONO,
            "text asked for in Geist Mono was not shaped from ui/fonts/GeistMono-Variable.ttf"
        );
    }

    /// **Every document kuid makes goes through the one door.** Each
    /// `HtmlDocument::from_html(` in `main.rs` and `mutation.rs` — production and test —
    /// is handed [`config`], or a `DocumentConfig` built on it; a site that goes back to
    /// `DocumentConfig::default()` lays its text out in the host's faces and loses nothing
    /// a type checker can see.
    #[test]
    fn every_kuid_document_is_made_with_this_context() {
        let mut sites = 0;
        for (file, src) in [
            ("main.rs", include_str!("main.rs")),
            ("mutation.rs", include_str!("mutation.rs")),
        ] {
            for (at, _) in src.match_indices("HtmlDocument::from_html(") {
                let line = src[..at].lines().count();
                if src[..at]
                    .lines()
                    .last()
                    .is_some_and(|l| l.trim_start().starts_with("//"))
                {
                    continue;
                }
                // The call's arguments: up to the parenthesis that closes it.
                let mut depth = 0;
                let args = src[at..]
                    .char_indices()
                    .find_map(|(i, c)| {
                        match c {
                            '(' => depth += 1,
                            ')' => depth -= 1,
                            _ => {}
                        }
                        (depth == 0 && c == ')').then(|| &src[at..at + i])
                    })
                    .expect("the call closes");
                assert!(
                    args.contains("fonts::config()"),
                    "{file}:{line}: a document made without fonts::config(): {args}"
                );
                sites += 1;
            }
        }
        // document_at, ground_document, the background window's document and the two
        // replacement documents in handle_kuid_event, and sixteen test documents.
        assert_eq!(
            sites, 21,
            "a document site was added or lost — count it here"
        );
    }
}
