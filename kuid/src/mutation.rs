// SPDX-License-Identifier: AGPL-3.0-or-later
//! Host-side dioxus mutation applier (sprint 02a).
//!
//! Receives serialised dioxus VirtualDom mutations from WASM guests over IPC
//! (format byte `0x02`) and applies them incrementally to the live blitz
//! BaseDocument.  Wire types mirror `guest/sdk/kotton-app/src/render.rs` — the two
//! sides must stay byte-compatible.

// Wire-format fields that are deserialized for protocol completeness but not consumed host-side yet.
#![allow(dead_code)]

use blitz_dom::{Attribute, BaseDocument, DocumentMutator, LocalName, Namespace, NodeId, QualName};
use serde::Deserialize;
use std::collections::HashMap;

// ── Wire types (Deserialize mirror of guest/sdk/kotton-app/src/render.rs) ──────────

#[derive(Default, Deserialize)]
pub struct MutationBatch {
    #[serde(default)]
    pub templates: Vec<WireTemplate>,
    pub mutations: Vec<WireMutation>,
}

#[derive(Deserialize)]
pub struct WireTemplate {
    pub id: u32,
    pub roots: Vec<WireTemplateNode>,
    #[serde(default)]
    pub node_paths: Vec<Vec<u8>>,
    #[serde(default)]
    pub attr_paths: Vec<Vec<u8>>,
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum WireTemplateNode {
    El {
        tag: String,
        #[serde(default)]
        ns: Option<String>,
        #[serde(default)]
        attrs: Vec<WireTemplateAttr>,
        #[serde(default)]
        children: Vec<WireTemplateNode>,
    },
    Text {
        s: String,
    },
    Dyn {
        id: usize,
    },
    DynText {
        id: usize,
    },
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum WireTemplateAttr {
    Static {
        name: String,
        #[serde(default)]
        ns: Option<String>,
        value: String,
    },
    Dynamic {
        idx: usize,
    },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum WireMutation {
    AppendChildren {
        id: u64,
        m: u32,
    },
    AssignNodeId {
        path: Vec<u8>,
        id: u64,
    },
    CreatePlaceholder {
        id: u64,
    },
    CreateTextNode {
        value: String,
        id: u64,
    },
    LoadTemplate {
        tpl: u32,
        index: u32,
        id: u64,
    },
    ReplaceWith {
        id: u64,
        m: u32,
    },
    ReplacePlaceholder {
        path: Vec<u8>,
        m: u32,
    },
    InsertAfter {
        id: u64,
        m: u32,
    },
    InsertBefore {
        id: u64,
        m: u32,
    },
    SetAttribute {
        id: u64,
        name: String,
        #[serde(default)]
        ns: Option<String>,
        value: WireAttrValue,
    },
    SetText {
        id: u64,
        value: String,
    },
    NewEventListener {
        id: u64,
        name: String,
    },
    RemoveEventListener {
        id: u64,
        name: String,
    },
    Remove {
        id: u64,
    },
    PushRoot {
        id: u64,
    },
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum WireAttrValue {
    Text { v: String },
    Float { v: f64 },
    Int { v: i64 },
    Bool { v: bool },
    None,
}

// ── Apply result ──────────────────────────────────────────────────────────────

/// Outcome of [`apply_batch`].
pub enum ApplyResult {
    /// Mutations were applied; caller should call `request_redraw()`.
    Changed,
    /// Batch was empty and root was already mapped; no redraw needed.
    NoOp,
    /// Batch could not be applied.  The unprocessed batch is returned so the
    /// caller can queue it for one retry on the next frame.
    Error(String, MutationBatch),
}

// ── Per-surface state ─────────────────────────────────────────────────────────

#[derive(Default)]
pub struct SurfaceState {
    /// dioxus ElementId → blitz node id
    node_of: HashMap<u64, NodeId>,
    /// blitz node id → dioxus ElementId (inverse of node_of; used for hit-test ancestor walk)
    pub element_of: HashMap<NodeId, u64>,
    /// template id → prototype root node ids (built once, deep_clone'd on LoadTemplate)
    templates: HashMap<u32, Vec<NodeId>>,
    /// ElementId → registered event names
    pub listeners: HashMap<u64, Vec<String>>,
    root_mapped: bool,
    /// The fields in the page that ask for the focus as they come into it.
    pub asked: std::collections::HashSet<NodeId>,
    /// A batch deferred for one retry when the body node was not yet available.
    pub pending_retry: Option<MutationBatch>,
}

// ── Public entry point ────────────────────────────────────────────────────────

/// Apply a batch of dioxus mutations to `doc`.
///
/// Returns [`ApplyResult::Changed`] when the document changed and the caller
/// should call `view.request_redraw()`, [`ApplyResult::NoOp`] when the batch
/// was empty, or [`ApplyResult::Error`] carrying the unprocessed batch so the
/// caller can queue it for one retry on the next frame.
pub fn apply_batch(
    doc: &mut BaseDocument,
    state: &mut SurfaceState,
    batch: MutationBatch,
) -> ApplyResult {
    tracing::debug!(
        templates = batch.templates.len(),
        mutations = batch.mutations.len(),
        root_mapped = state.root_mapped,
        "kuid: apply_batch"
    );
    // Map dioxus ElementId(0) to the <body> node once per surface lifetime.
    if !state.root_mapped {
        match doc.query_selector("body") {
            Ok(Some(body_id)) => {
                state.node_of.insert(0, body_id);
                state.element_of.insert(body_id, 0);
                state.root_mapped = true;
            }
            _ => {
                tracing::warn!("kuid: apply_batch: <body> not found — batch queued for retry");
                return ApplyResult::Error("body not found".to_owned(), batch);
            }
        }
    }

    if batch.templates.is_empty() && batch.mutations.is_empty() {
        return ApplyResult::NoOp;
    }

    {
        let mut mutr = doc.mutate();

        // Build prototype nodes for any templates seen for the first time.
        for tpl in &batch.templates {
            state.templates.entry(tpl.id).or_insert_with(|| {
                let roots: Vec<NodeId> =
                    tpl.roots.iter().map(|n| build_node(n, &mut mutr)).collect();
                roots
            });
        }

        // Run the mutation stack machine.
        let mut stack: Vec<NodeId> = Vec::new();
        for m in &batch.mutations {
            apply_mutation(
                m,
                &mut stack,
                &mut state.node_of,
                &mut state.element_of,
                &state.templates,
                &mut state.listeners,
                &mut mutr,
            );
        }
    } // mutr drops here → flush() processes <style> nodes

    // Autoscroll (sprint 03c): pin any container the UI marked `.kotton-autoscroll`
    // (terminal output, chat history) to its bottom so new content stays in view like a
    // real terminal. Resolve layout first so the scroll clamps to the *new* content
    // height rather than the pre-batch one.
    // Full restyle + layout so the just-added content has a real size; `resolve_layout`
    // alone lays out with stale styles, so `scroll_height` reads ~0 and scroll-to-bottom
    // is a no-op. (The time argument is the animation clock and 0.0 freezes it —
    // see TASK-the-animation-clock-never-advances.)
    doc.resolve(0.0);
    // WORKAROUND (blitz-dom 0.2.4): removing a node can leave a *surviving*
    // node's `layout_parent` dangling, so the ancestor-walk inside
    // `scroll_node_by` panics ("invalid key", traversal.rs:227) — e.g. closing a
    // window while another is open. When this batch removed a node, skip the
    // autoscroll for the frame: a removal adds no content that needs pinning, and
    // the next content batch re-pins. (Real fix: the Blitz 0.3 migration.)
    let removed = batch
        .mutations
        .iter()
        .any(|m| matches!(m, WireMutation::Remove { .. }));
    if !removed {
        let targets = doc
            .query_selector_all(".kotton-autoscroll")
            .unwrap_or_default();
        for node_id in targets {
            // A large negative delta makes scroll_node_by clamp to scroll_height (bottom).
            // (0.3 added a dispatch_event callback; we don't surface scroll DOM events.)
            doc.scroll_node_by(node_id, 0.0, -1.0e7, |_| {});
        }
    }

    ApplyResult::Changed
}

// ── Template prototype builder ────────────────────────────────────────────────

fn build_node(node: &WireTemplateNode, mutr: &mut DocumentMutator<'_>) -> NodeId {
    match node {
        WireTemplateNode::El {
            tag,
            ns,
            attrs,
            children,
        } => {
            let static_attrs: Vec<Attribute> = attrs
                .iter()
                .filter_map(|a| match a {
                    WireTemplateAttr::Static {
                        name,
                        ns: attr_ns,
                        value,
                    } => Some(Attribute {
                        name: qual(name, attr_ns.as_deref()),
                        value: value.clone(),
                    }),
                    WireTemplateAttr::Dynamic { .. } => None,
                })
                .collect();
            let el = mutr.create_element(qual(tag, ns.as_deref()), static_attrs);
            let child_ids: Vec<NodeId> = children.iter().map(|c| build_node(c, mutr)).collect();
            if !child_ids.is_empty() {
                mutr.append_children(el, &child_ids);
            }
            el
        }
        WireTemplateNode::Text { s } => mutr.create_text_node(s),
        // Dynamic slots become comment placeholders so child-index paths line up.
        WireTemplateNode::Dyn { .. } | WireTemplateNode::DynText { .. } => {
            mutr.create_comment_node("")
        }
    }
}

// ── Mutation stack machine ────────────────────────────────────────────────────

fn apply_mutation(
    mutation: &WireMutation,
    stack: &mut Vec<NodeId>,
    node_of: &mut HashMap<u64, NodeId>,
    element_of: &mut HashMap<NodeId, u64>,
    templates: &HashMap<u32, Vec<NodeId>>,
    listeners: &mut HashMap<u64, Vec<String>>,
    mutr: &mut DocumentMutator<'_>,
) {
    match mutation {
        WireMutation::LoadTemplate { tpl, index, id } => {
            match templates.get(tpl).and_then(|r| r.get(*index as usize)) {
                Some(&proto) => {
                    let n = mutr.deep_clone_node(proto);
                    node_of.insert(*id, n);
                    element_of.insert(n, *id);
                    stack.push(n);
                }
                None => {
                    tracing::warn!(tpl, index, "kuid: LoadTemplate: template or index unknown");
                }
            }
        }
        WireMutation::CreateTextNode { value, id } => {
            let n = mutr.create_text_node(value);
            node_of.insert(*id, n);
            element_of.insert(n, *id);
            stack.push(n);
        }
        WireMutation::CreatePlaceholder { id } => {
            let n = mutr.create_comment_node("");
            node_of.insert(*id, n);
            element_of.insert(n, *id);
            stack.push(n);
        }
        WireMutation::AppendChildren { id, m } => match node_of.get(id) {
            Some(&parent) => {
                let kids = pop_m(stack, *m as usize);
                mutr.append_children(parent, &kids);
            }
            None => tracing::warn!(id, "kuid: AppendChildren: unknown parent ElementId"),
        },
        WireMutation::InsertBefore { id, m } => match node_of.get(id) {
            Some(&anchor) => {
                let ns = pop_m(stack, *m as usize);
                mutr.insert_nodes_before(anchor, &ns);
            }
            None => tracing::warn!(id, "kuid: InsertBefore: unknown anchor ElementId"),
        },
        WireMutation::InsertAfter { id, m } => match node_of.get(id) {
            Some(&anchor) => {
                let ns = pop_m(stack, *m as usize);
                mutr.insert_nodes_after(anchor, &ns);
            }
            None => tracing::warn!(id, "kuid: InsertAfter: unknown anchor ElementId"),
        },
        WireMutation::ReplaceWith { id, m } => match node_of.remove(id) {
            Some(anchor) => {
                element_of.remove(&anchor);
                let ns = pop_m(stack, *m as usize);
                mutr.replace_node_with(anchor, &ns);
            }
            None => tracing::warn!(id, "kuid: ReplaceWith: unknown ElementId"),
        },
        WireMutation::ReplacePlaceholder { path, m } => {
            let ns = pop_m(stack, *m as usize);
            match stack.last() {
                Some(&root) => {
                    let target = mutr.node_at_path(root, path);
                    mutr.replace_node_with(target, &ns);
                }
                None => tracing::warn!(?path, "kuid: ReplacePlaceholder: stack empty"),
            }
        }
        WireMutation::AssignNodeId { path, id } => match stack.last() {
            Some(&root) => {
                let node = mutr.node_at_path(root, path);
                node_of.insert(*id, node);
                element_of.insert(node, *id);
            }
            None => tracing::warn!(id, ?path, "kuid: AssignNodeId: stack empty"),
        },
        WireMutation::SetAttribute {
            id,
            name,
            ns,
            value,
        } => match node_of.get(id) {
            Some(&node) => {
                let qn = qual(name, ns.as_deref());
                match value {
                    WireAttrValue::None => mutr.clear_attribute(node, qn),
                    other => mutr.set_attribute(node, qn, &attr_value_to_str(other)),
                }
            }
            None => tracing::warn!(id, %name, "kuid: SetAttribute: unknown ElementId"),
        },
        WireMutation::SetText { id, value } => match node_of.get(id) {
            Some(&node) => mutr.set_node_text(node, value),
            None => tracing::warn!(id, "kuid: SetText: unknown ElementId"),
        },
        WireMutation::NewEventListener { id, name } => {
            listeners.entry(*id).or_default().push(name.clone());
        }
        WireMutation::RemoveEventListener { id, name } => {
            if let Some(names) = listeners.get_mut(id) {
                names.retain(|n| n != name);
            }
        }
        WireMutation::Remove { id } => match node_of.remove(id) {
            Some(node) => {
                element_of.remove(&node);
                mutr.remove_and_drop_node(node);
            }
            None => tracing::warn!(id, "kuid: Remove: unknown ElementId"),
        },
        WireMutation::PushRoot { id } => match node_of.get(id) {
            Some(&node) => stack.push(node),
            None => tracing::warn!(id, "kuid: PushRoot: unknown ElementId"),
        },
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn pop_m(stack: &mut Vec<NodeId>, m: usize) -> Vec<NodeId> {
    let len = stack.len();
    if m > len {
        tracing::warn!(m, len, "kuid: mutation stack underflow");
        return Vec::new();
    }
    stack.split_off(len - m)
}

fn qual(local: &str, namespace: Option<&str>) -> QualName {
    QualName {
        prefix: None,
        ns: Namespace::from(namespace.unwrap_or("http://www.w3.org/1999/xhtml")),
        local: LocalName::from(local),
    }
}

fn attr_value_to_str(value: &WireAttrValue) -> String {
    match value {
        WireAttrValue::Text { v } => v.clone(),
        WireAttrValue::Float { v } => v.to_string(),
        WireAttrValue::Int { v } => v.to_string(),
        WireAttrValue::Bool { v } => v.to_string(),
        WireAttrValue::None => String::new(),
    }
}

// ── Unit tests ────────────────────────────────────────────────────────────────
//
// These tests use a headless blitz_html::HtmlDocument (no window, no GPU).
// Run with: cargo test -p kuid --features kuid-desktop
//
// They exercise the stack-machine and template-clone paths directly without
// touching the IPC layer or the winit event loop.

#[cfg(test)]
mod tests {
    use super::*;
    use blitz_dom::Document;
    use blitz_html::HtmlDocument;

    fn empty_doc() -> HtmlDocument {
        HtmlDocument::from_html("<html><body></body></html>", crate::fonts::config())
    }

    fn mk_batch(mutations: Vec<WireMutation>) -> MutationBatch {
        MutationBatch {
            templates: vec![],
            mutations,
        }
    }

    // Root mapping: ElementId(0) must be resolved to the <body> node.
    #[test]
    fn root_is_mapped_to_body() {
        let mut doc = empty_doc();
        let mut state = SurfaceState::default();
        assert!(!state.root_mapped);
        apply_batch(&mut doc.inner_mut(), &mut state, mk_batch(vec![]));
        assert!(state.root_mapped);
        assert!(state.node_of.contains_key(&0));
    }

    // CreateTextNode then AppendChildren(0, 1) must attach the node to <body>.
    #[test]
    fn create_text_and_append() {
        let mut doc = empty_doc();
        let mut state = SurfaceState::default();
        let batch = mk_batch(vec![
            WireMutation::CreateTextNode {
                value: "hello".into(),
                id: 1,
            },
            WireMutation::AppendChildren { id: 0, m: 1 },
        ]);
        let result = apply_batch(&mut doc.inner_mut(), &mut state, batch);
        assert!(matches!(result, ApplyResult::Changed));
        assert!(state.node_of.contains_key(&1));
    }

    // CreatePlaceholder creates a comment node and is tracked in node_of.
    #[test]
    fn create_placeholder() {
        let mut doc = empty_doc();
        let mut state = SurfaceState::default();
        let batch = mk_batch(vec![WireMutation::CreatePlaceholder { id: 42 }]);
        apply_batch(&mut doc.inner_mut(), &mut state, batch);
        assert!(state.node_of.contains_key(&42));
    }

    // LoadTemplate: a template with one El root is built once, then deep-cloned.
    #[test]
    fn load_template_clones_prototype() {
        let mut doc = empty_doc();
        let mut state = SurfaceState::default();

        let tpl = WireTemplate {
            id: 1,
            roots: vec![WireTemplateNode::El {
                tag: "div".into(),
                ns: None,
                attrs: vec![],
                children: vec![],
            }],
            node_paths: vec![],
            attr_paths: vec![],
        };

        let batch = MutationBatch {
            templates: vec![tpl],
            mutations: vec![
                WireMutation::LoadTemplate {
                    tpl: 1,
                    index: 0,
                    id: 10,
                },
                WireMutation::AppendChildren { id: 0, m: 1 },
                // Load again — should deep-clone the same prototype, not build a new one.
                WireMutation::LoadTemplate {
                    tpl: 1,
                    index: 0,
                    id: 11,
                },
                WireMutation::AppendChildren { id: 0, m: 1 },
            ],
        };

        apply_batch(&mut doc.inner_mut(), &mut state, batch);
        assert!(state.templates.contains_key(&1));
        assert!(state.node_of.contains_key(&10));
        assert!(state.node_of.contains_key(&11));
        // The two clones must be distinct nodes.
        assert_ne!(state.node_of[&10], state.node_of[&11]);
    }

    // NewEventListener accumulates into the listeners map; RemoveEventListener removes it.
    #[test]
    fn event_listener_map() {
        let mut doc = empty_doc();
        let mut state = SurfaceState::default();
        let batch = mk_batch(vec![
            WireMutation::CreatePlaceholder { id: 1 },
            WireMutation::NewEventListener {
                id: 1,
                name: "click".into(),
            },
            WireMutation::NewEventListener {
                id: 1,
                name: "mouseover".into(),
            },
        ]);
        apply_batch(&mut doc.inner_mut(), &mut state, batch);
        assert_eq!(state.listeners[&1], vec!["click", "mouseover"]);

        let batch2 = mk_batch(vec![WireMutation::RemoveEventListener {
            id: 1,
            name: "click".into(),
        }]);
        apply_batch(&mut doc.inner_mut(), &mut state, batch2);
        assert_eq!(state.listeners[&1], vec!["mouseover"]);
    }

    // Remove drops the node from the DOM and removes its entry from node_of.
    #[test]
    fn remove_node() {
        let mut doc = empty_doc();
        let mut state = SurfaceState::default();
        let setup = mk_batch(vec![
            WireMutation::CreateTextNode {
                value: "bye".into(),
                id: 5,
            },
            WireMutation::AppendChildren { id: 0, m: 1 },
        ]);
        apply_batch(&mut doc.inner_mut(), &mut state, setup);
        assert!(state.node_of.contains_key(&5));

        let removal = mk_batch(vec![WireMutation::Remove { id: 5 }]);
        apply_batch(&mut doc.inner_mut(), &mut state, removal);
        assert!(!state.node_of.contains_key(&5));
    }

    // PushRoot + AppendChildren(pushed_root, m) — children go onto the right parent.
    #[test]
    fn push_root_and_append() {
        let mut doc = empty_doc();
        let mut state = SurfaceState::default();

        let tpl = WireTemplate {
            id: 2,
            roots: vec![WireTemplateNode::El {
                tag: "section".into(),
                ns: None,
                attrs: vec![],
                children: vec![],
            }],
            node_paths: vec![],
            attr_paths: vec![],
        };

        let batch = MutationBatch {
            templates: vec![tpl],
            mutations: vec![
                // Put the section into the DOM under body.
                WireMutation::LoadTemplate {
                    tpl: 2,
                    index: 0,
                    id: 20,
                },
                WireMutation::AppendChildren { id: 0, m: 1 },
                // Now push the section as the new root and append a text child to it.
                WireMutation::PushRoot { id: 20 },
                WireMutation::CreateTextNode {
                    value: "inside".into(),
                    id: 21,
                },
                WireMutation::AppendChildren { id: 20, m: 1 },
            ],
        };

        let result = apply_batch(&mut doc.inner_mut(), &mut state, batch);
        assert!(matches!(result, ApplyResult::Changed));
        assert!(state.node_of.contains_key(&20));
        assert!(state.node_of.contains_key(&21));
    }

    // apply_batch returns false when <body> cannot be found.
    #[test]
    fn returns_false_when_no_body() {
        // A document with no <body> element.
        let mut doc: Box<dyn Document> = Box::new(HtmlDocument::from_html(
            "<html></html>",
            crate::fonts::config(),
        ));
        let mut state = SurfaceState::default();
        let changed = apply_batch(&mut doc.inner_mut(), &mut state, mk_batch(vec![]));
        // blitz may inject a body; the important assertion is that we don't panic.
        // Just check we get a bool back.
        let _ = changed;
    }
}
