// SPDX-License-Identifier: AGPL-3.0-or-later
//! What is under the pointer is what is drawn there.
//!
//! blitz's hit test does not read a clip. A box that hides what overflows it is walked as if it
//! hid nothing, so a row scrolled out of sight still answers for the place it would have been
//! drawn at, over the header above the list. blitz paints by the clip, so the picture was right
//! and the press was not.
//!
//! This is the one place kuid asks a document what is under a point. It asks blitz, holds the
//! answer against the clips the paint walk applies, and, when the answer is hidden there, takes
//! what is hidden out of the walk and asks again: the press goes to what the hidden thing was
//! covering. Everything is put back before the call returns.
//!
//! blitz also asks for itself: when a button moves, to find what takes the focus, and at the end
//! of every layout, to hover again. [`DrawnDocument`] and [`resolve`] cover those two.
//!
//! It reads documents and no pixels, so both builds share it.

use std::sync::Arc;

use blitz_dom::{BaseDocument, DocGuard, DocGuardMut, Document, Node, NodeId};
use blitz_html::HtmlDocument;
use blitz_traits::{events::UiEvent, shell::DummyShellProvider};

/// Further than any document is wide: where a raised box is put to be out of the walk.
const AWAY: f32 = 1.0e30;

/// How a node is reached from the one that paints it.
#[derive(Clone, Copy)]
enum Reached {
    /// In its place in the flow: its index in `paint_children`.
    InFlow(usize),
    /// By its `z-index`, from a stacking context: its index there. A clip between the two does
    /// not apply to it, in the paint walk or here.
    Raised(usize),
}

/// The node that paints `id`, and how it reaches it. `None` for a node with no box of its own.
fn painter(doc: &BaseDocument, id: NodeId) -> Option<(NodeId, Reached)> {
    let parent = doc.get_node(id)?.layout_parent.get()?;
    let in_flow = doc.get_node(parent)?.paint_children.borrow();
    if let Some(at) = in_flow
        .as_ref()
        .and_then(|c| c.iter().position(|c| *c == id))
    {
        return Some((parent, Reached::InFlow(at)));
    }
    let mut above = Some(parent);
    while let Some(node) = above.and_then(|id| doc.get_node(id)) {
        let raised = node
            .stacking_context
            .as_ref()
            .and_then(|s| s.children.iter().position(|c| c.node_id == id));
        if let Some(at) = raised {
            return Some((node.id, Reached::Raised(at)));
        }
        above = node.layout_parent.get();
    }
    None
}

/// Whether this box hides what overflows it, as the paint walk decides it.
fn clips(node: &Node) -> bool {
    let overflow = node.style().overflow;
    // `Visible` is the default, and its type is not one this crate can name.
    overflow.x != Default::default() || overflow.y != Default::default()
}

/// The node to take out of the walk because `hit`, or something it is inside, is not drawn at
/// `(x, y)`. `None` when it is drawn there.
fn hidden(doc: &BaseDocument, hit: NodeId, is_text: bool, x: f32, y: f32) -> Option<NodeId> {
    let root = doc.try_root_element()?.id;
    // Text answers with the element that styles it, which may be a span with no box.
    let mut at = hit;
    while is_text && at != root && painter(doc, at).is_none() {
        at = doc.get_node(at)?.layout_parent.get()?;
    }
    let mut path = vec![(at, None)];
    while at != root {
        let (by, how) = painter(doc, at)?;
        path.last_mut()?.1 = Some((by, how));
        path.push((by, None));
        at = by;
    }
    path.reverse();

    let scale = doc.viewport().scale_f64();
    let mut p = kurbo::Point::new(x.into(), y.into());
    for (i, &(id, reached)) in path.iter().enumerate() {
        let node = doc.get_node(id)?;
        if let Some((by, Reached::Raised(n))) = reached {
            let from = doc.get_node(by)?.stacking_context.as_ref()?.children[n].position;
            p -= kurbo::Vec2::new(from.x.into(), from.y.into());
        }
        let layout = node.final_layout();
        p -= kurbo::Vec2::new(layout.location.x.into(), layout.location.y.into());
        if let Some(t) = *node.transform() {
            // The transform is in device pixels.
            let device = t.inverse() * kurbo::Point::new(p.x * scale, p.y * scale);
            p = kurbo::Point::new(device.x / scale, device.y / scale);
        }
        let border_box = kurbo::Rect::new(
            0.0,
            0.0,
            layout.size.width.into(),
            layout.size.height.into(),
        );
        let padding_box = kurbo::Rect::new(
            layout.border.left.into(),
            layout.border.top.into(),
            border_box.x1 - f64::from(layout.border.right),
            border_box.y1 - f64::from(layout.border.bottom),
        );
        let scroll = *node.scroll_offset();
        let inner = path.get(i + 1).map(|(id, _)| *id);
        if inner.is_none() && !is_text {
            // The box itself. blitz adds its scroll to the point before it reads its bounds, so
            // a scrolled one answers above its own top edge.
            let scrolled = scroll.x != 0.0 || scroll.y != 0.0;
            return (scrolled && !border_box.contains(p)).then_some(id);
        }
        // The root's overflow is the viewport's, and the paint walk does not clip by it.
        if id != root && clips(node) && !padding_box.contains(p) {
            // On its border the box is drawn and only what is in it is not.
            return Some(inner.filter(|_| border_box.contains(p)).unwrap_or(id));
        }
        p += kurbo::Vec2::new(scroll.x, scroll.y);
    }
    None
}

/// One node out of the walk, and what puts it back.
enum Moved {
    InFlow {
        by: NodeId,
        at: usize,
        id: NodeId,
    },
    Raised {
        by: NodeId,
        at: usize,
        x: f32,
        y: f32,
    },
}

/// The nodes that would answer for a point and are not drawn there, out of the hit test's walk
/// until [`Self::put_back`]. No layout, no style and no paint may run in between.
#[must_use = "the document is missing nodes until they are put back"]
struct SetAside(Vec<Moved>);

impl SetAside {
    /// Take them out for `(x, y)`, in page coordinates, and say what is drawn there.
    fn at(doc: &mut BaseDocument, x: f32, y: f32) -> (Self, Option<NodeId>) {
        let mut moved = Self(Vec::new());
        loop {
            let Some(hit) = doc.hit(x, y) else {
                return (moved, None);
            };
            let out = hidden(doc, hit.node_id, hit.is_text, x, y);
            // Each turn takes one node out, so this ends.
            if !out.is_some_and(|id| moved.take(doc, id)) {
                return (moved, Some(hit.node_id));
            }
        }
    }

    fn take(&mut self, doc: &mut BaseDocument, id: NodeId) -> bool {
        let Some((by, reached)) = painter(doc, id) else {
            return false;
        };
        let Some(node) = doc.get_node_mut(by) else {
            return false;
        };
        match reached {
            Reached::InFlow(at) => {
                if let Some(children) = node.paint_children.get_mut() {
                    children.remove(at);
                }
                self.0.push(Moved::InFlow { by, at, id });
            }
            Reached::Raised(at) => {
                if let Some(context) = node.stacking_context.as_mut() {
                    let position = &mut context.children[at].position;
                    let (x, y) = (position.x, position.y);
                    (position.x, position.y) = (AWAY, AWAY);
                    self.0.push(Moved::Raised { by, at, x, y });
                }
            }
        }
        true
    }

    fn put_back(self, doc: &mut BaseDocument) {
        for moved in self.0.into_iter().rev() {
            match moved {
                Moved::InFlow { by, at, id } => {
                    if let Some(children) = doc
                        .get_node_mut(by)
                        .and_then(|n| n.paint_children.get_mut().as_mut())
                    {
                        children.insert(at, id);
                    }
                }
                Moved::Raised { by, at, x, y } => {
                    if let Some(context) = doc
                        .get_node_mut(by)
                        .and_then(|n| n.stacking_context.as_mut())
                    {
                        let position = &mut context.children[at].position;
                        (position.x, position.y) = (x, y);
                    }
                }
            }
        }
    }
}

/// The node drawn at `(x, y)`, in page coordinates.
pub(crate) fn hit(doc: &mut BaseDocument, x: f32, y: f32) -> Option<NodeId> {
    let (aside, hit) = SetAside::at(doc, x, y);
    aside.put_back(doc);
    hit
}

/// Hover the node drawn at `(x, y)`, in page coordinates. Answers whether the hover changed.
pub(crate) fn hover(doc: &mut BaseDocument, x: f32, y: f32) -> bool {
    let (aside, _) = SetAside::at(doc, x, y);
    let changed = doc.set_hover_to(x, y);
    aside.put_back(doc);
    changed
}

/// Style and lay `doc` out, with the pointer at `pointer` in client coordinates if it is in this
/// document.
///
/// blitz hovers again at the end of a layout, by its own hit test. So the hover is set before,
/// for the style this pass computes, and again after. Where blitz's answer is a hidden node that
/// is two changes in every pass, each of which asks the window for another frame, so the window
/// hears only whether the hover ended up somewhere else.
pub(crate) fn resolve(doc: &mut BaseDocument, now: f64, pointer: Option<(f32, f32)>) {
    let before = doc.get_hover_node_id();
    // A document that is not hovered was told the pointer left, or never saw it.
    let Some((x, y)) = pointer.filter(|_| before.is_some()) else {
        doc.resolve(now);
        return;
    };
    let page = |doc: &BaseDocument| {
        let scroll = doc.viewport_scroll();
        (x + scroll.x as f32, y + scroll.y as f32)
    };
    let (px, py) = page(doc);
    let (aside, _) = SetAside::at(doc, px, py);
    let covered = !aside.0.is_empty();
    let window =
        covered.then(|| std::mem::replace(&mut doc.shell_provider, Arc::new(DummyShellProvider)));
    doc.set_hover_to(px, py);
    aside.put_back(doc);
    doc.resolve(now);
    let (px, py) = page(doc);
    hover(doc, px, py);
    if let Some(window) = window {
        doc.shell_provider = window;
        if doc.get_hover_node_id() != before {
            doc.shell_provider.set_cursor(doc.get_cursor());
            doc.shell_provider.request_redraw();
        }
    }
}

/// A document whose presses land on what is drawn: every document kuid shows is one.
///
/// blitz hit-tests a pointer event for itself, several times over, to hover, to focus and to
/// place a caret. The hidden nodes are out of its walk for the whole of the event.
pub(crate) struct DrawnDocument(pub(crate) HtmlDocument);

impl Document for DrawnDocument {
    fn inner(&self) -> DocGuard<'_> {
        self.0.inner()
    }

    fn inner_mut(&mut self) -> DocGuardMut<'_> {
        self.0.inner_mut()
    }

    fn handle_ui_event(&mut self, event: UiEvent) {
        let aside = match &event {
            UiEvent::PointerMove(e)
            | UiEvent::PointerDown(e)
            | UiEvent::PointerUp(e)
            | UiEvent::PointerCancel(e) => {
                Some(SetAside::at(&mut self.0, e.page_x(), e.page_y()).0)
            }
            _ => None,
        };
        self.0.handle_ui_event(event);
        if let Some(aside) = aside {
            aside.put_back(&mut self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        button_up_in, chrome_tests::layer_at, click_target_in, content_under, layer_pointer_event,
        move_pointer_over_layers, mutation::SurfaceState, wheel_into_layer, ButtonUp,
        CompositedLayer, SurfaceRole,
    };
    use blitz_traits::events::MouseEventButton;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SCALE: f32 = 2.0;
    const X: f32 = 120.0;
    /// In the header, which is the first 40 pixels.
    const HEAD: f32 = 20.0;

    /// A fixed header over a box of rows that scrolls. `more` is style that comes last.
    fn page(more: &str) -> String {
        let rows: String = (0..60)
            .map(|n| format!("<div class=\"row\" id=\"row{n}\">row {n}</div>"))
            .collect();
        format!(
            "<html><head><style>
              * {{ margin:0; padding:0; }}
              html, body {{ height:100%; }}
              body {{ display:flex; flex-direction:column; }}
              #head {{ flex:none; height:40px; }}
              #head:hover {{ background:#ff0000; }}
              #pane {{ flex:1; min-height:0; overflow-y:auto; }}
              .row {{ height:44px; }}
              {more}
            </style></head><body>
              <div id=\"head\">Path</div>
              <div id=\"pane\">{rows}</div>
            </body></html>"
        )
    }

    /// The page as an app's window over the desktop, built and laid out as kuid does it.
    fn window(more: &str) -> CompositedLayer {
        let rect = kurbo::Rect::from_origin_size((50.0, 30.0), (360.0, 320.0));
        let mut layer = layer_at("files", SurfaceRole::Window, None, rect, true);
        let size = crate::viewport_of(layer.content_rect(), SCALE);
        layer.doc = crate::document_at(&page(more), size, SCALE);
        // Twice: blitz bounds what a `z-index` raises by the layout before this one.
        layer.doc.inner_mut().resolve(0.0);
        layer.doc.inner_mut().resolve(0.0);
        layer
    }

    /// The id of the element with one, from `node` up.
    fn named(doc: &BaseDocument, node: Option<NodeId>) -> String {
        let mut at = node;
        while let Some(node) = at.and_then(|id| doc.get_node(id)) {
            let id = node.attrs().and_then(|attrs| {
                let mut attrs = attrs.iter();
                attrs.find(|a| a.name.local.as_ref() == "id")
            });
            if let Some(id) = id {
                return id.value.to_string();
            }
            at = node.parent;
        }
        String::new()
    }

    fn drawn_at(layer: &mut CompositedLayer, y: f32) -> String {
        let mut doc = layer.doc.inner_mut();
        let at = hit(&mut doc, X, y);
        named(&doc, at)
    }

    /// Press and release at `y` as the app does, and name what the guest is told was clicked,
    /// what blitz pressed, and what is hovered.
    fn click(layer: &mut CompositedLayer, y: f32) -> [String; 3] {
        let mut state = SurfaceState::default();
        {
            let doc = layer.doc.inner();
            let ids = doc.query_selector_all("#head, .row").unwrap();
            for (n, id) in (1u64..).zip(ids) {
                state.element_of.insert(id, n);
                state.listeners.entry(n).or_default().push("click".into());
            }
        }
        let main = MouseEventButton::Main;
        let down = layer_pointer_event(layer.doc.as_ref(), X, y, main, main.into());
        layer.doc.handle_ui_event(UiEvent::PointerDown(down));
        let pressed = layer.doc.inner().get_mousedown_node_id();
        button_up_in(layer, X, y, ButtonUp::Over);
        let told = click_target_in(layer.doc.as_mut(), &state, X, y);
        let told = told.and_then(|n| {
            let of = state.element_of.iter().find(|(_, of)| **of == n);
            of.map(|(id, _)| *id)
        });
        let doc = layer.doc.inner();
        [told, pressed, doc.get_hover_node_id()].map(|id| named(&doc, id))
    }

    fn wheel(layer: &mut CompositedLayer, y: f32, by: f64) {
        wheel_into_layer(layer.doc.as_mut(), X, y, 0.0, -by);
        layer.doc.inner_mut().resolve(0.0);
    }

    /// blitz's own answer, which is what these tests are about not giving.
    fn blitz_says(layer: &CompositedLayer, y: f32) -> String {
        let doc = layer.doc.inner();
        let at = doc.hit(X, y).map(|h| h.node_id);
        named(&doc, at)
    }

    #[test]
    fn a_click_above_a_scrolled_list_is_the_headers_and_one_in_it_is_the_row_drawn_there() {
        let mut layer = window("");
        assert_eq!(click(&mut layer, HEAD), ["head"; 3]);
        assert_eq!(click(&mut layer, 50.0), ["row0"; 3]);

        // Ten rows go up out of the box, and lie under the header and above it.
        wheel(&mut layer, 120.0, 440.0);
        assert_eq!(blitz_says(&layer, HEAD), "row9", "the fault, in blitz");
        assert_eq!(click(&mut layer, HEAD), ["head"; 3]);
        assert_eq!(click(&mut layer, 50.0), ["row10"; 3]);

        wheel(&mut layer, 120.0, 44.0);
        assert_eq!(click(&mut layer, HEAD), ["head"; 3]);
        assert_eq!(click(&mut layer, 50.0), ["row11"; 3]);
    }

    /// The same on each way a box can be painted: in the flow and raised by its `z-index`, with
    /// a border, and transformed.
    #[test]
    fn the_clip_is_read_however_the_box_is_painted() {
        for more in [
            "#pane, #head { position:relative; z-index:1; }",
            "#pane { position:relative; } .row { position:relative; z-index:3; }",
            "#pane { transform:translate(0px, 0px); }",
            "#pane { overflow-y:hidden; }",
            "body { overflow:hidden; }",
        ] {
            let mut layer = window(more);
            let pane = {
                let doc = layer.doc.inner();
                doc.query_selector("#pane").unwrap().unwrap()
            };
            let mut doc = layer.doc.inner_mut();
            doc.get_node_mut(pane).unwrap().scroll_offset_mut().y = 440.0;
            doc.resolve(0.0);
            drop(doc);
            if !more.contains(".row") {
                assert_eq!(drawn_at(&mut layer, HEAD), "head", "{more}");
            }
            assert_eq!(drawn_at(&mut layer, 50.0), "row10", "{more}");
        }

        let mut layer = window("#pane { border-top:10px solid #000; }");
        wheel(&mut layer, 120.0, 440.0);
        assert_eq!(drawn_at(&mut layer, HEAD), "head");
        assert_eq!(
            drawn_at(&mut layer, 45.0),
            "pane",
            "its border hides no row"
        );
        assert_eq!(drawn_at(&mut layer, 55.0), "row10");
    }

    /// Asking changes nothing: the lists the paint walk reads are as they were.
    #[test]
    fn what_was_set_aside_is_put_back() {
        let raised = "#pane, #head { position:relative; z-index:1; }";
        for more in ["", raised] {
            let mut layer = window(more);
            wheel(&mut layer, 120.0, 440.0);
            let lists = |layer: &CompositedLayer| {
                let doc = layer.doc.inner();
                let ids = doc.query_selector_all("*").unwrap();
                ids.iter()
                    .map(|id| {
                        let node = doc.get_node(*id).unwrap();
                        format!("{:?} {:?}", node.paint_children, node.stacking_context)
                    })
                    .collect::<Vec<_>>()
            };
            let before = lists(&layer);
            let mut doc = layer.doc.inner_mut();
            let (aside, _) = SetAside::at(&mut doc, X, HEAD);
            assert!(!aside.0.is_empty(), "the fixture sets something aside");
            aside.put_back(&mut doc);
            drop(doc);
            assert_eq!(lists(&layer), before, "{more}");
        }
    }

    /// A pointer that moves onto the header lights the header, and it stays lit through the
    /// layout every frame does, which asks blitz to hover again.
    #[test]
    fn the_hover_is_what_is_drawn_and_stays_so_through_a_frame() {
        let mut layers = [window("")];
        wheel(&mut layers[0], 120.0, 440.0);
        let origin = layers[0].content_rect().origin();
        let point = origin + kurbo::Vec2::new(X.into(), HEAD.into());
        assert_eq!(content_under(&layers, point), Some(0));
        move_pointer_over_layers(&mut layers, None, point);
        let hovered = |layer: &CompositedLayer| {
            let doc = layer.doc.inner();
            named(&doc, doc.get_hover_node_id())
        };
        assert_eq!(hovered(&layers[0]), "head");

        let window = Arc::new(Asked(AtomicUsize::new(0)));
        layers[0].doc.inner_mut().shell_provider = window.clone();
        for _ in 0..3 {
            resolve(&mut layers[0].doc.inner_mut(), 0.0, Some((X, HEAD)));
            assert_eq!(hovered(&layers[0]), "head");
        }
        assert_eq!(
            window.0.load(Ordering::Relaxed),
            0,
            "a pointer at rest asks for no frame"
        );
        layers[0].doc.inner_mut().resolve(0.0);
        assert_eq!(hovered(&layers[0]), "row9", "the fault, in blitz");
    }

    /// A window that counts the frames it is asked for.
    struct Asked(AtomicUsize);

    impl blitz_traits::shell::ShellProvider for Asked {
        fn request_redraw(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
}
