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
//! covering. A search that finds no answer in a fixed number of passes answers nothing. Everything
//! is put back before the call returns.
//!
//! blitz also asks for itself: when a button moves, to find what takes the focus, and at the end
//! of every layout, to hover again. [`DrawnDocument`] and [`resolve`] cover those two.
//!
//! It reads documents and no pixels, so both builds share it.

use std::sync::Arc;

use blitz_dom::{BaseDocument, DocGuard, DocGuardMut, Document, Node, NodeId};
use blitz_html::HtmlDocument;
use blitz_traits::{events::UiEvent, shell::DummyShellProvider};

/// Further than any document is wide: where the whole page is put to be under no point.
const AWAY: f32 = 1.0e30;

/// How many hidden things one point is asked past. Each pass takes one out and walks the page
/// again, so this is also what a page can make a pointer move cost. A point with this many
/// hidden things over it has nothing under it.
const PASSES: usize = 32;

/// How far outside its box a point may be and still be on it: blitz adds up the same offsets in
/// `f32`, and the two sums may round to either side of an edge two boxes share.
const HAIR: f64 = 1.0 / 64.0;

/// How a node is reached from the one that paints it.
#[derive(Clone, Copy)]
enum Reached {
    /// In its place in the flow: its index in `paint_children`.
    InFlow(usize),
    /// By its `z-index`, from a stacking context: its index there. A clip between the two does
    /// not apply to it, in the paint walk or here.
    Raised(usize),
}

/// The node that paints `id`, and how it reaches it. `None` for a node nothing paints as a box:
/// text, a span, or one that is set aside.
///
/// A node can be listed twice. A box that stops being a stacking context keeps the list it had,
/// and both walks go on reading it. The outermost list is the one they come to first.
///
/// The parent is not always the one that lists a node in the flow: a button in a span is painted
/// by the block the line is in, and its parent is the span from the layout that builds the line
/// until the next one.
fn painter(doc: &BaseDocument, id: NodeId) -> Option<(NodeId, Reached)> {
    let mut in_flow = None;
    let mut raised = None;
    let mut above = doc.get_node(id)?.layout_parent.get();
    while let Some(node) = above.and_then(|id| doc.get_node(id)) {
        if in_flow.is_none() {
            let children = node.paint_children.borrow();
            let at = children.iter().flatten().position(|c| *c == id);
            in_flow = at.map(|at| (node.id, Reached::InFlow(at)));
        }
        let context = node.stacking_context.as_ref();
        if let Some(at) = context.and_then(|s| s.children.iter().position(|c| c.node_id == id)) {
            raised = Some((node.id, Reached::Raised(at)));
        }
        above = node.layout_parent.get();
    }
    raised.or(in_flow)
}

/// Whether this box hides what overflows it, by its `overflow`, as the paint walk decides it.
///
/// `contain: paint` is left out: the paint walk clips by it too, and here what it hides still
/// answers.
fn clips(node: &Node) -> bool {
    let overflow = node.style().overflow;
    // `Visible` is the default, and its type is not one this crate can name.
    overflow.x != Default::default() || overflow.y != Default::default()
}

/// The node to take out of the walk because `hit`, or something it is inside, is not drawn at
/// `(x, y)`. `None` when it is drawn there.
///
/// **In a scrolling box that is itself scaled or rotated, the answer may be the box and not the
/// row.** The paint walk moves what is in such a box by its scroll in the window's axes, and this
/// moves it in the box's own, so a row that is drawn may be judged to be elsewhere and set aside.
/// Where it is something around the scrolling box that is scaled or rotated, blitz's own hit test
/// is off by the same, and the answer may be a row drawn elsewhere in the box.
fn hidden(doc: &BaseDocument, hit: NodeId, is_text: bool, x: f32, y: f32) -> Option<NodeId> {
    let root = doc.try_root_element()?.id;
    // Text answers with the element that styles it, which may be a span with no box.
    let mut at = hit;
    while is_text && at != root && painter(doc, at).is_none() {
        let Some(parent) = doc.get_node(at).and_then(|n| n.layout_parent.get()) else {
            return Some(hit);
        };
        at = parent;
    }
    let mut path = vec![(at, None)];
    while at != root {
        // Named by the walk and painted by nothing: it is not known to be drawn anywhere.
        let Some((by, how)) = painter(doc, at) else {
            return Some(at);
        };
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
            if !device.is_finite() {
                // It has no inverse: it draws the box flat, on no point. blitz compares the
                // point with the box's bounds all the same, and every such comparison lets a
                // NaN through.
                return Some(id);
            }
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
            // The box itself, which blitz does not always hold to its own edges: it adds the
            // box's scroll to the point before it reads them. Text has no box to be held to: it
            // may be drawn past the edge of the one it is in, and blitz answers by the glyph.
            return (!border_box.inflate(HAIR, HAIR).contains(p)).then_some(id);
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

/// Puts one node back where it was taken from.
type PutBack = Box<dyn FnOnce(&mut BaseDocument)>;

/// The nodes that would answer for a point and are not drawn there, out of the hit test's walk
/// until [`Self::put_back`]. No layout, no style and no paint may run in between.
#[must_use = "the document is missing nodes until they are put back"]
struct SetAside(Vec<PutBack>);

impl SetAside {
    /// Take them out for `(x, y)`, in page coordinates, and say what is drawn there.
    ///
    /// **This ends on every page.** A pass takes one node out of one list and nothing puts one in,
    /// a pass that names a node already out of every list is the last, and there are at most
    /// [`PASSES`]. A search that ends without an answer takes the whole page out, so whatever
    /// blitz asks for itself before it is put back finds nothing there either.
    fn at(doc: &mut BaseDocument, x: f32, y: f32) -> (Self, Option<NodeId>) {
        let mut aside = Self(Vec::new());
        for _ in 0..PASSES {
            let Some(hit) = doc.hit(x, y) else {
                return (aside, None);
            };
            let Some(out) = hidden(doc, hit.node_id, hit.is_text, x, y) else {
                return (aside, Some(hit.node_id));
            };
            if !aside.take(doc, out) {
                break;
            }
        }
        aside.take_page(doc);
        (aside, None)
    }

    /// Take `id` out of the list the walks come to it by first. `false` if it is in none.
    fn take(&mut self, doc: &mut BaseDocument, id: NodeId) -> bool {
        let Some((by, reached)) = painter(doc, id) else {
            return false;
        };
        let Some(node) = doc.get_node_mut(by) else {
            return false;
        };
        match reached {
            Reached::InFlow(at) => {
                let Some(children) = node.paint_children.get_mut() else {
                    return false;
                };
                children.remove(at);
                self.0.push(Box::new(move |doc| {
                    let node = doc.get_node_mut(by);
                    if let Some(children) = node.and_then(|n| n.paint_children.get_mut().as_mut()) {
                        children.insert(at, id);
                    }
                }));
            }
            Reached::Raised(at) => {
                let Some(context) = node.stacking_context.as_mut() else {
                    return false;
                };
                // The list is those below the flow and then those above it, split by a count.
                let below = u32::from(at < context.negative_z_count as usize);
                let child = context.children.remove(at);
                context.negative_z_count -= below;
                self.0.push(Box::new(move |doc| {
                    let node = doc.get_node_mut(by);
                    if let Some(context) = node.and_then(|n| n.stacking_context.as_mut()) {
                        context.children.insert(at, child);
                        context.negative_z_count += below;
                    }
                }));
            }
        }
        true
    }

    /// Take everything out: no point is on the page until it is put back.
    fn take_page(&mut self, doc: &mut BaseDocument) {
        let Some(root) = doc.try_root_element().map(|root| root.id) else {
            return;
        };
        let Some(node) = doc.get_node_mut(root) else {
            return;
        };
        // Its transform too: one with no inverse would bring it back under every point.
        let transform = node.transform_mut().take();
        let location = &mut node.final_layout_mut().location;
        let (x, y) = (location.x, location.y);
        (location.x, location.y) = (AWAY, AWAY);
        self.0.push(Box::new(move |doc| {
            if let Some(node) = doc.get_node_mut(root) {
                *node.transform_mut() = transform;
                let location = &mut node.final_layout_mut().location;
                (location.x, location.y) = (x, y);
            }
        }));
    }

    fn put_back(self, doc: &mut BaseDocument) {
        for put_back in self.0.into_iter().rev() {
            put_back(doc);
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
/// hears only of a hover that ended up somewhere else, or that this layout was not styled for.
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
    // What asks for a frame during this layout is not heard, and no frame is lost by it: the
    // caller draws this layout as soon as it is back, and reads whether the document is still
    // animating for itself. Nothing here loads anything, so no request made later holds the
    // stand-in. A hover that ended up other than the one this layout was styled for is the one
    // change it does not draw, and that is asked for below.
    let window =
        covered.then(|| std::mem::replace(&mut doc.shell_provider, Arc::new(DummyShellProvider)));
    doc.set_hover_to(px, py);
    aside.put_back(doc);
    let styled_for = doc.get_hover_node_id();
    doc.resolve(now);
    let (px, py) = page(doc);
    hover(doc, px, py);
    if let Some(window) = window {
        doc.shell_provider = window;
        let after = doc.get_hover_node_id();
        if after != before {
            doc.shell_provider.set_cursor(doc.get_cursor());
        }
        if after != before || after != styled_for {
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
        button_up_in, chrome_tests::layer_at, content_under, event_target_in, layer_pointer_event,
        move_pointer_over_layers, mutation::SurfaceState, wheel_into_layer, ButtonUp,
        CompositedLayer, SurfaceRole,
    };
    use blitz_traits::events::MouseEventButton;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const SCALE: f32 = 2.0;
    const X: f32 = 120.0;
    /// In the header, which is the first 40 pixels.
    const HEAD: f32 = 20.0;

    /// `count` boxes, each made from its number.
    fn listed(count: usize, one: impl Fn(usize) -> String) -> String {
        (0..count).map(one).collect()
    }

    fn rows(count: usize) -> String {
        listed(count, |n| {
            format!("<div class=\"row\" id=\"row{n}\">row {n}</div>")
        })
    }

    /// Sixty rows under a header.
    fn page(more: &str) -> String {
        page_of(&rows(60), more)
    }

    /// A fixed header over a box of rows that scrolls. `more` is style that comes last.
    fn page_of(rows: &str, more: &str) -> String {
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

    fn window(more: &str) -> CompositedLayer {
        window_of(&page(more))
    }

    /// The page as an app's window over the desktop, built and laid out as kuid does it.
    fn window_of(html: &str) -> CompositedLayer {
        let rect = kurbo::Rect::from_origin_size((50.0, 30.0), (360.0, 320.0));
        let mut layer = layer_at("files", SurfaceRole::Window, None, rect, true);
        let size = crate::viewport_of(layer.content_rect(), SCALE);
        layer.doc = crate::document_at(html, size, SCALE);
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
        drawn_at_xy(layer, X, y)
    }

    fn drawn_at_xy(layer: &mut CompositedLayer, x: f32, y: f32) -> String {
        let mut doc = layer.doc.inner_mut();
        let at = hit(&mut doc, x, y);
        named(&doc, at)
    }

    /// Scroll a box to `(x, y)`, with no layout after.
    fn scroll(layer: &mut CompositedLayer, of: &str, x: f64, y: f64) {
        let mut doc = layer.doc.inner_mut();
        let id = doc.query_selector(of).unwrap().unwrap();
        let offset = doc.get_node_mut(id).unwrap().scroll_offset_mut();
        (offset.x, offset.y) = (x, y);
    }

    /// Take the opacity off a box that raises rows by it, scroll the list, and lay it out.
    fn no_longer_raises(layer: &mut CompositedLayer, of: &str) {
        scroll(layer, "#pane", 0.0, 440.0);
        let mut doc = layer.doc.inner_mut();
        let id = doc.query_selector(of).unwrap().unwrap();
        doc.set_style_property(id, "opacity", "1");
        doc.resolve(0.0);
        doc.resolve(0.0);
    }

    /// Every list both walks read, and where the page is.
    fn lists(layer: &CompositedLayer) -> Vec<String> {
        let doc = layer.doc.inner();
        let ids = doc.query_selector_all("*").unwrap();
        ids.iter()
            .map(|id| {
                let node = doc.get_node(*id).unwrap();
                let at = (node.final_layout().location, node.transform());
                format!(
                    "{:?} {:?} {at:?}",
                    node.paint_children, node.stacking_context
                )
            })
            .collect()
    }

    /// What `ask` answers. A search that does not end is a failure here and not a hung run.
    fn ends<T: Send + 'static>(ask: impl FnOnce() -> T + Send + 'static) -> T {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || tell.send(ask()));
        let answer = told.recv_timeout(std::time::Duration::from_secs(30));
        answer.expect("the search ends, and does not panic")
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
        let told = event_target_in(layer.doc.as_mut(), &state, "click", X, y);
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
        // More below the flow than there are passes, so the page is taken out as well.
        let below = "#pane { position:relative; z-index:1; }
                     .row { position:relative; z-index:-1; transform:scaleY(0); }";
        for (more, y) in [("", HEAD), (raised, HEAD), (below, 60.0)] {
            let mut layer = window(more);
            wheel(&mut layer, 120.0, 440.0);
            let before = lists(&layer);
            let mut doc = layer.doc.inner_mut();
            let (aside, _) = SetAside::at(&mut doc, X, y);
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

    /// The one frame a layout does need after it: it was styled for a hover that it then moved.
    #[test]
    fn a_hover_the_layout_was_not_styled_for_asks_for_a_frame() {
        let mut layer = window("");
        wheel(&mut layer, 120.0, 440.0);
        let mut doc = layer.doc.inner_mut();
        let asked = Arc::new(Asked(AtomicUsize::new(0)));
        hover(&mut doc, X, 50.0);
        let row = doc.get_hover_node_id();
        assert_eq!(named(&doc, row), "row10");
        doc.shell_provider = asked.clone();
        // The header goes, and the row that was hovered is drawn where it was.
        let head = doc.query_selector("#head").unwrap().unwrap();
        doc.set_style_property(head, "display", "none");
        resolve(&mut doc, 0.0, Some((X, HEAD)));
        assert_eq!(doc.get_hover_node_id(), row);
        assert_eq!(asked.0.load(Ordering::Relaxed), 1);
    }

    /// A transform with no inverse draws its box on no point, however the box is reached.
    #[test]
    fn a_box_a_transform_flattens_is_under_no_point_and_the_search_ends() {
        let over = "position:absolute; top:0; left:0; width:360px; height:300px;";
        for (more, there) in [
            (
                format!("#pane {{ {over} z-index:1; overflow:hidden; transform:scaleY(0); }}"),
                "head",
            ),
            (
                format!("#pane {{ {over} z-index:1; overflow:visible; transform:scale(0); }}"),
                "head",
            ),
            (format!("#pane {{ {over} transform:scaleX(0); }}"), "head"),
            ("html { transform:scaleY(0); }".to_string(), ""),
        ] {
            let case = more.clone();
            let (blitz, ours, same) = ends(move || {
                let mut layer = window(&more);
                let before = lists(&layer);
                let answers = (blitz_says(&layer, HEAD), drawn_at(&mut layer, HEAD));
                (answers.0, answers.1, lists(&layer) == before)
            });
            assert!(
                blitz.starts_with("row"),
                "the fault, in blitz: {blitz} {case}"
            );
            assert_eq!(ours, there, "{case}");
            assert!(same, "put back: {case}");
        }
    }

    /// A box that stops being a stacking context keeps the list it had, so what it raised is
    /// listed twice.
    #[test]
    fn a_row_raised_by_a_box_that_no_longer_raises_it_ends_the_search() {
        let (listed, at, same) = ends(|| {
            let mut layer = window(
                "#pane { opacity:0.5; border-top:10px solid #000; }
                    .row { position:relative; z-index:1; }",
            );
            no_longer_raises(&mut layer, "#pane");
            let listed = {
                let doc = layer.doc.inner();
                let row = doc.query_selector("#row9").unwrap().unwrap();
                let all = doc.query_selector_all("*").unwrap();
                let lists = all
                    .iter()
                    .filter_map(|id| doc.get_node(*id).unwrap().stacking_context.as_ref());
                lists
                    .filter(|s| s.children.iter().any(|c| c.node_id == row))
                    .count()
            };
            let before = lists(&layer);
            let at = [HEAD, 45.0, 55.0].map(|y| drawn_at(&mut layer, y));
            (listed, at, lists(&layer) == before)
        });
        assert_eq!(listed, 2, "blitz keeps the list");
        // Raised from the page now, where the box's clip does not reach it: it is drawn over
        // the header and the box's border, and answers there.
        assert_eq!(at, ["row9", "row9", "row10"]);
        assert!(same, "put back");
    }

    /// Both of the lists a row is in are behind the clip, so it is taken out of each.
    #[test]
    fn a_row_in_two_lists_and_hidden_in_both_answers_from_neither() {
        let at = ends(|| {
            let rows = rows(60);
            let mut layer = window_of(&format!(
                "<html><head><style>
                  * {{ margin:0; padding:0; }}
                  #pane {{ height:200px; border-top:40px solid #000; overflow-y:auto; opacity:0.9; }}
                  #list {{ opacity:0.5; }}
                  .row {{ height:44px; position:relative; z-index:1; }}
                </style></head><body>
                  <div id=\"pane\"><div id=\"list\">{rows}</div></div>
                </body></html>"
            ));
            no_longer_raises(&mut layer, "#list");
            [HEAD, 50.0].map(|y| drawn_at(&mut layer, y))
        });
        assert_eq!(at, ["pane", "row10"]);
    }

    /// Past the limit there is no answer, for kuid's question or for any of blitz's own.
    #[test]
    fn a_point_with_more_hidden_over_it_than_there_are_passes_is_on_nothing() {
        let [under, over] = [PASSES - 1, PASSES].map(|count| {
            ends(move || {
                let mut layer = window_of(&page_of(
                    &rows(count),
                    ".row { position:absolute; top:-40px; left:0; width:360px; z-index:1;
                            transform:scaleY(0); }",
                ));
                let before = lists(&layer);
                let at = drawn_at(&mut layer, HEAD);
                let clicked = click(&mut layer, HEAD);
                assert_eq!(lists(&layer), before);
                (at, clicked)
            })
        });
        let all = |name: &str| (name.to_string(), [name; 3].map(String::from));
        assert_eq!(under, all("head"));
        assert_eq!(over, all(""));
    }

    /// blitz moves what is in a line by the padding of the box the line is in, twice, and so
    /// names a button beside where it is drawn. Nothing here is scrolled.
    #[test]
    fn the_answer_is_drawn_at_the_point_under_any_transform_that_has_an_inverse() {
        for (css, transform) in [
            ("none", kurbo::Affine::IDENTITY),
            (
                "translate(20px, 10px)",
                kurbo::Affine::translate((20.0, 10.0)),
            ),
            ("scale(0.5)", kurbo::Affine::scale(0.5)),
            (
                "rotate(90deg)",
                kurbo::Affine::rotate(std::f64::consts::FRAC_PI_2),
            ),
        ] {
            let mut layer = window_of(&format!(
                "<html><head><style>
                  * {{ margin:0; padding:0; }}
                  #line {{ position:absolute; box-sizing:border-box; top:100px; left:0;
                           width:360px; height:40px; padding-left:60px; transform:{css}; }}
                  #button {{ display:inline-block; width:100px; height:30px; }}
                </style></head><body>
                  <div id=\"line\"><div id=\"button\"></div></div>
                </body></html>"
            ));
            let centre = kurbo::Vec2::new(180.0, 20.0);
            let mut at = |x: f64, y: f64| {
                let p = transform * (kurbo::Point::new(x, y) - centre);
                let p = p + centre + kurbo::Vec2::new(0.0, 100.0);
                drawn_at_xy(&mut layer, p.x as f32, p.y as f32)
            };
            assert_eq!(at(130.0, 15.0), "button", "{css}");
            assert_eq!(at(190.0, 15.0), "line", "{css}: the button ends at 160");
            assert_eq!(at(190.0, 45.0), "", "{css}: past the bottom of the line");
        }

        // A scrolled list that is transformed hides its rows from the header all the same.
        for css in ["translate(0px, 0px)", "scale(0.9)", "rotate(2deg)"] {
            let mut layer = window(&format!("#pane {{ transform:{css}; }}"));
            scroll(&mut layer, "#pane", 0.0, 440.0);
            assert_eq!(drawn_at(&mut layer, HEAD), "head", "{css}");
        }
    }

    #[test]
    fn a_list_in_a_list_is_read_through_both_scrolls() {
        let rows = rows(60);
        let mut layer = window_of(&format!(
            "<html><head><style>
              * {{ margin:0; padding:0; }}
              #head {{ height:40px; }}
              #outer {{ height:200px; overflow-y:auto; }}
              #gap {{ height:100px; }}
              #inner {{ height:150px; overflow-y:auto; }}
              .row {{ height:44px; }}
            </style></head><body>
              <div id=\"head\"></div>
              <div id=\"outer\"><div id=\"gap\"></div><div id=\"inner\">{rows}</div></div>
            </body></html>"
        ));
        scroll(&mut layer, "#outer", 0.0, 50.0);
        scroll(&mut layer, "#inner", 0.0, 440.0);
        // The inner list is drawn from 90 to 240.
        assert!(
            blitz_says(&layer, 60.0).starts_with("row"),
            "the fault, in blitz"
        );
        assert_eq!(drawn_at(&mut layer, HEAD), "head");
        assert_eq!(drawn_at(&mut layer, 60.0), "gap");
        assert_eq!(drawn_at(&mut layer, 95.0), "row10");
    }

    #[test]
    fn a_strip_scrolled_sideways_hides_what_went_past_its_edge() {
        let cells = listed(30, |n| format!("<div class=\"cell\" id=\"cell{n}\"></div>"));
        let mut layer = window_of(&format!(
            "<html><head><style>
              * {{ margin:0; padding:0; }}
              body {{ display:flex; }}
              #side {{ flex:none; width:100px; height:200px; }}
              #strip {{ flex:1; min-width:0; height:200px; display:flex; overflow-x:auto; }}
              .cell {{ flex:none; width:50px; height:200px; }}
            </style></head><body>
              <div id=\"side\"></div><div id=\"strip\">{cells}</div>
            </body></html>"
        ));
        scroll(&mut layer, "#strip", 500.0, 0.0);
        let blitz = {
            let doc = layer.doc.inner();
            named(&doc, doc.hit(60.0, 50.0).map(|h| h.node_id))
        };
        assert_eq!(blitz, "cell9", "the fault, in blitz");
        assert_eq!(drawn_at_xy(&mut layer, 60.0, 50.0), "side");
        assert_eq!(drawn_at_xy(&mut layer, 110.0, 50.0), "cell10");
    }

    /// CSS would draw it past the box, which is not what it is positioned by. blitz's paint walk
    /// clips it, and what is drawn is what answers.
    #[test]
    fn an_absolute_child_is_hidden_by_the_box_the_paint_walk_clips_it_by() {
        let mut layer = window_of(
            "<html><head><style>
              * { margin:0; padding:0; }
              #under { height:300px; }
              #box { height:50px; overflow:hidden; }
              #child { position:absolute; top:0; left:0; width:360px; height:150px; }
            </style></head><body>
              <div id=\"under\"><div id=\"box\"><div id=\"child\"></div></div></div>
            </body></html>",
        );
        assert_eq!(blitz_says(&layer, 100.0), "child", "the fault, in blitz");
        assert_eq!(drawn_at(&mut layer, 100.0), "under");
        assert_eq!(drawn_at(&mut layer, 25.0), "child");
    }

    /// Text and a button in a span, as the first layout after the rows were built leaves them:
    /// the button's parent is then the span, which paints nothing.
    #[test]
    fn what_is_in_a_span_is_hidden_with_its_row() {
        let rows = listed(60, |n| {
            format!(
                "<div class=\"row\"><span><i id=\"text{n}\">ww</i><b id=\"button{n}\"></b></span></div>"
            )
        });
        let html = page_of(
            &rows,
            "b { display:inline-block; width:60px; height:44px; vertical-align:top; }
             i { line-height:44px; }",
        );
        let mut layer = window_of(&html);
        let size = crate::viewport_of(layer.content_rect(), SCALE);
        layer.doc = crate::document_at(&html, size, SCALE);
        for layouts in [1, 2] {
            layer.doc.inner_mut().resolve(0.0);
            scroll(&mut layer, "#pane", 0.0, 440.0);
            for (x, name) in [(8.0, "text"), (60.0, "button")] {
                let middle = 20.0;
                let blitz = {
                    let doc = layer.doc.inner();
                    named(&doc, doc.hit(x, middle).map(|h| h.node_id))
                };
                assert_eq!(blitz, format!("{name}9"), "the fault, in blitz");
                assert_eq!(
                    drawn_at_xy(&mut layer, x, middle),
                    "head",
                    "{name}, layout {layouts}"
                );
                let shown = drawn_at_xy(&mut layer, x, 64.0);
                assert_eq!(shown, format!("{name}10"), "layout {layouts}");
            }
        }
    }

    /// A window that counts the frames it is asked for.
    struct Asked(AtomicUsize);

    impl blitz_traits::shell::ShellProvider for Asked {
        fn request_redraw(&self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
}
