// SPDX-License-Identifier: AGPL-3.0-or-later
//! **A one-line text field in an app's page takes the keys.**
//!
//! Blitz edits the field: its caret, its selection and the text an input method is composing are
//! Blitz's own, in the app's document. What is here is which field has the keys, what a key is to
//! it, and what its app is told.
//!
//! Only the window with the keyboard has a field with the keys, so what is typed reaches the app
//! that drew the field and no other. A card of Kotton's is asked first
//! ([`KuidApp::prompt_takes`], [`KuidApp::note_takes`]), so nothing typed at one comes here.
//!
//! A field's edit is drawn from the document here. The app is told of it and is not waited for.

use crate::field::{printable, PromptKey, Step};
use crate::mutation::{self, ApplyResult, MutationBatch, SurfaceState};
use crate::{BackgroundMsg, KuidApp, PromptIme, SurfaceHandle};
use blitz_dom::{BaseDocument, Node, NodeId};
use blitz_traits::events::{BlitzImeEvent, UiEvent};
use kotton_wire::ipc::types::InputEventPayload;
use std::collections::HashMap;
use winit::{event::ElementState, event::WindowEvent, keyboard::PhysicalKey};

/// The most a field may hold, in bytes, for more to be typed or pasted into it. The whole line is
/// laid out again at every key.
const FIELD_MOST: usize = 64 * 1024;

/// The field that has the keys, and what is remembered about it.
#[derive(Default)]
pub(crate) struct AppField {
    at: Option<(SurfaceHandle, NodeId)>,
    /// Counts the fields that have had the keys, which names this one to the input method.
    nth: usize,
    /// The keys that went down in a field, and which one it was. Their repeats are that field's
    /// or nobody's, and no app hears them come up.
    down: HashMap<PhysicalKey, usize>,
    /// What the input method was last asked for this field's sake.
    ime: Option<PromptIme>,
}

/// Whether `node` is a one-line field that text can be typed into. Blitz draws what is in a
/// password field as it is, so that is not one.
fn is_field(node: &Node) -> bool {
    let mut attrs = node.attrs().into_iter().flatten();
    let input = node.element_data().and_then(|e| e.text_input_data());
    input.is_some_and(|t| !t.is_multiline)
        && !attrs.any(|a| match a.name.local.as_ref() {
            "disabled" | "readonly" => true,
            "type" => a.value.as_str() == "password",
            _ => false,
        })
}

/// The field in `doc` with the focus. One the app has no id for is not one: the app could not be
/// told what is typed there.
fn focused_field(doc: &BaseDocument, state: &SurfaceState) -> Option<NodeId> {
    let node = doc.get_focussed_node_id()?;
    (state.element_of.contains_key(&node) && is_field(doc.get_node(node)?)).then_some(node)
}

/// What is in the field `node`, without the text being composed there.
fn value(doc: &BaseDocument, node: NodeId) -> Option<String> {
    let input = doc.get_node(node)?.element_data()?.text_input_data()?;
    Some(input.editor.text().to_string())
}

fn is_composing(doc: &BaseDocument, node: NodeId) -> bool {
    let input = doc.get_node(node).and_then(Node::element_data);
    input
        .and_then(|e| e.text_input_data())
        .is_some_and(|t| t.editor.is_composing())
}

/// Where the caret of the field `node` is, in its document's viewport.
fn caret(doc: &BaseDocument, node: NodeId) -> Option<kurbo::Rect> {
    let node = doc.get_node(node)?;
    let input = node.element_data()?.text_input_data()?;
    let scale = f64::from(input.editor.try_layout()?.scale());
    let (at, layout) = (node.absolute_position(0.0, 0.0), node.final_layout());
    let x = f64::from(at.x + layout.content_box_x() - input.scroll_offset);
    let y = f64::from(at.y + layout.content_box_y());
    let y = y + node.text_input_v_centering_offset(scale);
    // An input method may hide the caret while it composes. The text it composes is there.
    let caret = input.editor.cursor_geometry(1.0);
    let caret = caret.unwrap_or_else(|| input.editor.ime_cursor_area());
    let part = |v: f64| v / scale;
    Some(kurbo::Rect::new(
        x + part(caret.x0),
        y + part(caret.y0),
        x + part(caret.x1),
        y + part(caret.y1),
    ))
}

/// What Blitz is told for a key that is the field's: a command by its AppKit name, which Blitz
/// answers on every system, or text. `None` for a key the field has no use for, which is the
/// app's.
fn edit(key: &PromptKey) -> Option<UiEvent> {
    let command = match key {
        PromptKey::Text(text) => {
            let text = printable(text.as_str()).as_str().to_owned();
            return Some(UiEvent::Ime(BlitzImeEvent::Commit(text)));
        }
        PromptKey::Composing(text, caret) => {
            let caret = caret.map(|at| at.min(text.as_str().len()));
            return Some(UiEvent::Ime(BlitzImeEvent::Preedit(
                text.as_str().to_owned(),
                caret.map(|at| (at, at)),
            )));
        }
        PromptKey::SelectAll => "selectAll:",
        PromptKey::Backspace => "deleteBackward:",
        PromptKey::Delete => "deleteForward:",
        PromptKey::Left => "moveLeft:",
        PromptKey::Right => "moveRight:",
        PromptKey::Home => "moveToBeginningOfLine:",
        PromptKey::End => "moveToEndOfLine:",
        PromptKey::Select(Step::Left) => "moveLeftAndModifySelection:",
        PromptKey::Select(Step::Right) => "moveRightAndModifySelection:",
        PromptKey::Select(Step::Home) => "moveToBeginningOfLineAndModifySelection:",
        PromptKey::Select(Step::End) => "moveToEndOfLineAndModifySelection:",
        PromptKey::Paste
        | PromptKey::Enter
        | PromptKey::Escape
        | PromptKey::Tab { .. }
        | PromptKey::Other => return None,
    };
    Some(UiEvent::AppleStandardKeybinding(command.into()))
}

/// **Apply an app's batch to its document**, as [`mutation::apply_batch`] does, and give the focus
/// to a field in it that asks for it.
pub(crate) fn apply(
    doc: &mut dyn blitz_dom::Document,
    state: &mut SurfaceState,
    batch: MutationBatch,
) -> ApplyResult {
    let applied = mutation::apply_batch(&mut doc.inner_mut(), state, batch);
    if matches!(applied, ApplyResult::Changed) {
        focus_what_asks(doc, state);
    }
    applied
}

/// Give the focus, with all of its value selected, to a field that has come into the page with
/// `autofocus` on it. A field asks once.
fn focus_what_asks(doc: &mut dyn blitz_dom::Document, state: &mut SurfaceState) {
    // An app's `false` is set as that word.
    let asks = doc
        .inner()
        .query_selector_all("input[autofocus]:not([autofocus=false])")
        .unwrap_or_default();
    let new = asks.iter().find(|id| !state.asked.contains(id)).copied();
    state.asked = asks.into_iter().collect();
    let Some(node) = new.filter(|id| doc.inner().get_node(*id).is_some_and(is_field)) else {
        return;
    };
    doc.inner_mut().set_focus_to(node);
    doc.handle_ui_event(UiEvent::AppleStandardKeybinding("selectAll:".into()));
}

impl KuidApp {
    /// **Say which field has the keys**: the one with the focus in the window with the keyboard.
    /// One that had them and has not now has lost the focus, and its app is told.
    pub(crate) fn settle_field(&mut self) {
        let layers = self.shown_layers().iter();
        let now = layers
            .filter(|l| l.focused && crate::on_screen(l))
            .find_map(|l| {
                let state = self.surfaces.get(&l.handle)?;
                Some((l.handle, focused_field(&l.doc.inner(), state)?))
            });
        if now != self.app_field.at {
            if let Some((handle, node)) = std::mem::replace(&mut self.app_field.at, now) {
                self.leave_field(handle, node);
            }
            self.app_field.nth += 1;
        }
        self.ask_field_ime();
    }

    /// The field `node` has lost the keys. What was being composed in it is dropped, and what the
    /// input method still sends of it goes nowhere ([`crate::Typing`]). Its app is sent `blur` if
    /// the field is still in the page and listens for it.
    fn leave_field(&mut self, handle: SurfaceHandle, node: NodeId) {
        self.typing.swallow_ime |= self.drop_composing(handle, node);
        let Some(layer) = self.composited.iter_mut().find(|l| l.handle == handle) else {
            return;
        };
        let mut doc = layer.doc.inner_mut();
        if doc.get_focussed_node_id() == Some(node) {
            doc.clear_focus();
        }
        if doc.get_node(node).is_none() {
            return;
        }
        drop(doc);
        layer.guest_raster.invalidate();
        self.request_desktop_redraw();
        let Some(state) = self.surfaces.get(&handle) else {
            return;
        };
        let id = state.element_of.get(&node);
        let listens = |id: &&u64| {
            let names = state.listeners.get(id);
            names.is_some_and(|names| names.iter().any(|n| n == "blur"))
        };
        if let Some(&id) = id.filter(listens) {
            self.tell_field_app(handle, id, "blur", None);
        }
    }

    fn tell_field_app(&self, handle: SurfaceHandle, id: u64, what: &str, value: Option<String>) {
        let _ = self.background_tx.send(BackgroundMsg::Input {
            handle,
            event: InputEventPayload::Dom {
                element_id: id,
                event_type: what.to_owned(),
                x: 0.0,
                y: 0.0,
                value,
            },
        });
    }

    /// Whether anything was being composed in the field.
    fn drop_composing(&mut self, handle: SurfaceHandle, node: NodeId) -> bool {
        let Some(layer) = self.composited.iter_mut().find(|l| l.handle == handle) else {
            return false;
        };
        let composing = is_composing(&layer.doc.inner(), node);
        if composing {
            let mut doc = layer.doc.inner_mut();
            doc.with_text_input(node, |mut driver| driver.clear_compose());
            drop(doc);
            layer.guest_raster.invalidate();
            self.request_desktop_redraw();
        }
        composing
    }

    /// **A press at `point` that is not on the field takes the focus from it.** One on the frame of
    /// the field's own window does not.
    pub(crate) fn press_beside_field(&mut self, point: kurbo::Point) {
        let Some((handle, node)) = self.app_field.at else {
            return;
        };
        let under = crate::layer_under(self.shown_layers(), point);
        let inside = crate::content_under(self.shown_layers(), point);
        let Some(idx) = self.composited.iter().position(|l| l.handle == handle) else {
            return;
        };
        let layer = &mut self.composited[idx];
        let on_it = under == Some(idx)
            && inside.is_none_or(|_| {
                let content = layer.content_rect();
                let (x, y) = ((point.x - content.x0) as f32, (point.y - content.y0) as f32);
                let at = crate::layer_pointer_coords(layer.doc.as_ref(), x, y);
                crate::drawn::hit(&mut layer.doc.inner_mut(), at.page_x, at.page_y) == Some(node)
            });
        if !on_it {
            layer.doc.inner_mut().clear_focus();
        }
    }

    /// The button came up in the window that `handle` names. Blitz takes the focus from a field
    /// when that is beside it, and a press that began on the field leaves it there.
    pub(crate) fn field_keeps_the_focus(&mut self, handle: SurfaceHandle) {
        let field = self.app_field.at.filter(|(at, _)| *at == handle);
        let layer = self.composited.iter_mut().find(|l| l.handle == handle);
        if let (Some((_, node)), Some(layer)) = (field, layer) {
            let mut doc = layer.doc.inner_mut();
            // Where nothing has the focus Blitz answers with the root.
            let root = doc.try_root_element().map(|root| root.id);
            if doc.get_focussed_node_id() == root && doc.get_node(node).is_some() {
                doc.set_focus_to(node);
            }
        }
    }

    /// **A key, a paste or composed text is the field's that has the keys.** `true` means it is
    /// spent. A key the field has no use for, Enter and Escape among them, is the app's, and so is
    /// one that was down before the field had the keys. While text is being composed every key is
    /// the input method's.
    pub(crate) fn field_takes(&mut self, event: &WindowEvent) -> bool {
        let field = &mut self.app_field;
        let mut struck = None;
        match event {
            WindowEvent::KeyboardInput { event: ke, .. } => {
                let began_in = field.down.get(&ke.physical_key).copied();
                if ke.state == ElementState::Released {
                    return field.down.remove(&ke.physical_key).is_some();
                }
                if ke.repeat && (field.at.is_none() || began_in != Some(field.nth)) {
                    return began_in.is_some();
                }
                field.down.remove(&ke.physical_key);
                struck = Some(ke.physical_key);
            }
            WindowEvent::Focused(false) => field.down.clear(),
            _ => {}
        }
        let (Some((handle, node)), Some(key)) =
            (field.at, crate::typed_at_prompt(event, self.modifiers))
        else {
            return false;
        };
        let Some(layer) = self.composited.iter_mut().find(|l| l.handle == handle) else {
            return false;
        };
        let composing = is_composing(&layer.doc.inner(), node);
        let edit = match (&key, struck) {
            (_, Some(_)) if composing => None,
            (PromptKey::Paste, _) => {
                let text = self.clipboard.read().unwrap_or_default();
                edit(&PromptKey::Text(text.as_str().into()))
            }
            _ => match (edit(&key), struck) {
                (None, Some(_)) => return false,
                (edit, _) => edit,
            },
        };
        if let Some(physical) = struck {
            self.app_field.down.insert(physical, self.app_field.nth);
        }
        let before = value(&layer.doc.inner(), node).unwrap_or_default();
        let fits = |text: &String| !text.is_empty() && before.len() + text.len() <= FIELD_MOST;
        match edit {
            Some(UiEvent::Ime(BlitzImeEvent::Commit(text))) if !fits(&text) => return true,
            Some(edit) => {
                if composing && matches!(edit, UiEvent::Ime(BlitzImeEvent::Commit(_))) {
                    let done = UiEvent::Ime(BlitzImeEvent::Disabled);
                    layer.doc.handle_ui_event(done);
                }
                layer.doc.handle_ui_event(edit);
            }
            None => return true,
        }
        let after = value(&layer.doc.inner(), node).unwrap_or_default();
        layer.guest_raster.invalidate();
        self.request_desktop_redraw();
        let id = self.surfaces.get(&handle);
        let id = id.and_then(|state| state.element_of.get(&node).copied());
        if let (Some(id), true) = (id, after != before) {
            if let Some(after) = crate::echoed(after) {
                self.tell_field_app(handle, id, "input", Some(after));
            }
        }
        true
    }

    /// Ask the input method for composed text at the field's caret, and give it back when no field
    /// has the keys. Under a card it is not the field's, and what was being composed is dropped.
    fn ask_field_ime(&mut self) {
        let note = self.picking.as_ref().is_some_and(|p| p.note.is_some());
        let carded = self.prompt.is_some() || note;
        let mut wanted = PromptIme::Off;
        if let Some((handle, node)) = self.app_field.at {
            if carded {
                self.drop_composing(handle, node);
            } else if let Some(layer) = self.composited.iter().find(|l| l.handle == handle) {
                if let Some(caret) = caret(&layer.doc.inner(), node) {
                    wanted = PromptIme::On {
                        prompt: 0,
                        field: self.app_field.nth,
                        caret: caret + layer.content_rect().origin().to_vec2(),
                    };
                }
            }
        }
        let on = matches!(wanted, PromptIme::On { .. });
        let was = std::mem::replace(&mut self.app_field.ime, on.then_some(wanted));
        // A prompt and a card that is typed on ask for themselves.
        if was == self.app_field.ime || self.prompt.is_some() || self.has_a_drive_card() {
            return;
        }
        let Some(wid) = self.desktop_window() else {
            return;
        };
        if on {
            self.shell_ime.hold();
        } else {
            let mut wish = self.shell_ime.let_go();
            wish.enabled &= self.focused_editable(wid).is_some();
            if let Some(view) = self.inner.windows.get(&wid) {
                let shell = view.doc.inner().shell_provider.clone();
                crate::hand_back_ime(&*shell, wish);
            }
            return;
        }
        if let Some(view) = self.inner.windows.get(&wid) {
            for request in crate::ime_requests(was, wanted) {
                let _ = view.window.request_ime_update(request);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prompt_in_the_app::Desk;
    use crate::{ClipboardBridge, KuidEvent, SurfaceRole};
    use serde_json::{json, Value};
    use winit::event::{ButtonSource, Ime, MouseButton};
    use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey};

    /// The element ids of the field and of the box beside it in [`Page::shows`].
    const FIELD: u64 = 5;
    const BESIDE: u64 = 6;
    const NONE: [&str; 0] = [];

    struct Copied(String);
    impl ClipboardBridge for Copied {
        fn read(&self) -> Option<String> {
            Some(self.0.clone())
        }
    }

    /// A desk with windows on it that draw what an app's renderer would send.
    struct Page {
        desk: Desk,
        app: SurfaceHandle,
    }

    fn sets(name: &str, value: &str) -> Value {
        let value = json!({"t": "text", "v": value});
        json!({"op": "set_attribute", "id": FIELD, "name": name, "value": value})
    }

    impl Page {
        /// A window with a field in it that asks for the focus, holding `value`.
        fn rename(value: &str) -> Self {
            let mut page = Self {
                desk: Desk::new(),
                app: SurfaceHandle::mint(),
            };
            page.opens();
            page.shows(&[("value", value), ("autofocus", "true")]);
            page
        }

        fn opens(&mut self) {
            self.app = SurfaceHandle::mint();
            self.happens(KuidEvent::Open {
                handle: self.app,
                role: SurfaceRole::Window,
                edge: None,
                name: "Files".into(),
                width: 600,
                height: 400,
            });
        }

        /// Draws a field, and a box under it that listens for a click.
        fn shows(&mut self, attrs: &[(&str, &str)]) {
            let root = |id: u64, tag: &str, style: &str| {
                let style = json!({"t": "static", "name": "style", "value": style});
                json!({"id": id, "roots": [{"t": "el", "tag": tag, "attrs": [style]}]})
            };
            let load = |id: u64| json!({"op": "load_template", "tpl": id, "index": 0, "id": id});
            let hears =
                |id: u64, name: &str| json!({"op": "new_event_listener", "id": id, "name": name});
            let mut mutations = vec![load(FIELD), hears(FIELD, "blur")];
            mutations.extend(attrs.iter().map(|(name, value)| sets(name, value)));
            mutations.extend([load(BESIDE), hears(BESIDE, "click")]);
            mutations.push(json!({"op": "append_children", "id": 0, "m": 2}));
            let field = "display:block;width:200px;height:30px;padding:0;border:0";
            let templates = [
                root(FIELD, "input", field),
                root(BESIDE, "div", "height:200px"),
            ];
            self.commits(json!({"templates": templates, "mutations": mutations}));
        }

        fn commits(&mut self, batch: Value) {
            let mut patch = vec![2];
            patch.extend(serde_json::to_vec(&batch).unwrap());
            let handle = self.app;
            self.happens(KuidEvent::Commit { handle, patch });
        }

        /// The daemon sends `event`, and the event loop goes round.
        fn happens(&mut self, event: KuidEvent) {
            self.desk.app.queue.lock().unwrap().push_back(event);
            self.desk.app.drain_queue(&self.desk.events);
        }

        /// The middle of element `id`, on the desk.
        fn place(&self, id: u64) -> (f64, f64) {
            let mut layers = self.desk.app.composited.iter();
            let layer = layers.find(|l| l.handle == self.app).unwrap();
            let (doc, content) = (layer.doc.inner(), layer.content_rect());
            let elements = &self.desk.app.surfaces[&self.app].element_of;
            let (node, _) = elements.iter().find(|(_, at)| **at == id).unwrap();
            let node = doc.get_node(*node).unwrap();
            let (at, size) = (node.absolute_position(0.0, 0.0), node.final_layout().size);
            let (x, y) = (at.x + size.width / 2.0, at.y + size.height / 2.0);
            (content.x0 + f64::from(x), content.y0 + f64::from(y))
        }

        /// An event of the desk's window. There is no window here, so the app takes one that goes
        /// all the way through for the last of it, and is given the window again.
        fn event(&mut self, event: WindowEvent) {
            let desktop = self.desk.app.desktop.expect("a desktop");
            self.desk.event(event);
            let window = winit::window::WindowId::from_raw(1);
            self.desk.app.app_windows.insert(desktop, window);
            self.desk.app.set_desktop(Some(desktop));
            self.desk.app.drain_queue(&self.desk.events);
        }

        fn button(&mut self, state: ElementState, at: (f64, f64)) {
            self.event(WindowEvent::PointerButton {
                device_id: None,
                state,
                position: at.into(),
                primary: true,
                button: ButtonSource::Mouse(MouseButton::Left),
            });
        }

        fn clicks(&mut self, at: (f64, f64)) {
            self.button(ElementState::Pressed, at);
            self.button(ElementState::Released, at);
        }

        fn key(&mut self, logical: Key, state: ElementState, repeat: bool) {
            self.event(WindowEvent::KeyboardInput {
                device_id: None,
                event: winit::event::KeyEvent {
                    physical_key: KeyCode::KeyX.into(),
                    logical_key: logical.clone(),
                    text: None,
                    location: winit::keyboard::KeyLocation::Standard,
                    state,
                    repeat,
                    text_with_all_modifiers: None,
                    key_without_modifiers: logical,
                },
                is_synthetic: false,
            });
        }

        fn strikes(&mut self, key: NamedKey) {
            for state in [ElementState::Pressed, ElementState::Released] {
                self.key(Key::Named(key), state, false);
            }
        }

        fn types(&mut self, text: &str) {
            for c in text.chars() {
                for state in [ElementState::Pressed, ElementState::Released] {
                    self.key(Key::Character(c.to_string().into()), state, false);
                }
            }
        }

        fn chord(&mut self, key: &str) {
            self.desk.app.modifiers = match cfg!(target_os = "macos") {
                true => ModifiersState::META,
                false => ModifiersState::CONTROL,
            };
            self.types(key);
            self.desk.app.modifiers = ModifiersState::empty();
        }

        fn ime(&mut self, ime: Ime) {
            self.event(WindowEvent::Ime(ime));
        }

        /// What this app was sent since this was last asked. What the others were is lost.
        fn heard(&mut self) -> Vec<String> {
            let said = std::iter::from_fn(|| self.desk.said.try_recv().ok());
            said.filter_map(|said| match said {
                BackgroundMsg::Input { handle, event } if handle == self.app => Some(match event {
                    InputEventPayload::Dom {
                        element_id: id,
                        event_type,
                        value,
                        ..
                    } => format!("{event_type} {id} {}", value.unwrap_or_default()),
                    InputEventPayload::Key { key, pressed, .. } => {
                        format!("{key} {}", if pressed { "down" } else { "up" })
                    }
                    InputEventPayload::Pointer { action, .. } => format!("{action:?}"),
                    other => format!("{other:?}"),
                }),
                _ => None,
            })
            .collect()
        }

        /// What is in the field that has the keys, and what of it is selected.
        fn field(&self) -> Option<(String, String)> {
            let (handle, node) = self.desk.app.app_field.at?;
            let mut layers = self.desk.app.composited.iter();
            let doc = layers.find(|l| l.handle == handle)?.doc.inner();
            let input = doc.get_node(node)?.element_data()?.text_input_data()?;
            let selected = input.editor.selected_text().unwrap_or_default();
            Some((input.editor.raw_text().to_owned(), selected.to_owned()))
        }

        fn reads(&self, text: &str, selected: &str) {
            assert_eq!(self.field(), Some((text.to_owned(), selected.to_owned())));
        }
    }

    /// **A press gives a field the keys**, and its app is sent its value after each that changes
    /// it. Enter, Escape and every key that a line of text has no use for are the app's.
    #[test]
    fn a_press_on_a_field_gives_it_the_keys() {
        let mut page = Page::rename("ab");
        let (field, beside) = (page.place(FIELD), page.place(BESIDE));
        page.clicks(beside);
        page.heard();
        page.types("x");
        assert_eq!(page.heard(), ["x down", "x up"], "no field has the focus");

        page.clicks(field);
        page.reads("ab", "");
        page.heard();
        page.types("c");
        page.strikes(NamedKey::Home);
        page.types("d");
        page.strikes(NamedKey::Delete);
        page.strikes(NamedKey::End);
        page.strikes(NamedKey::Backspace);
        let values = ["input 5 abc", "input 5 dabc", "input 5 dbc", "input 5 db"];
        assert_eq!(page.heard(), values);
        page.desk.app.modifiers = ModifiersState::SHIFT;
        page.strikes(NamedKey::ArrowLeft);
        page.desk.app.modifiers = ModifiersState::empty();
        assert_eq!(page.heard(), NONE);
        for key in [NamedKey::Enter, NamedKey::Escape, NamedKey::Tab] {
            page.strikes(key);
            let heard = [format!("{key:?} down"), format!("{key:?} up")];
            assert_eq!(page.heard(), heard);
        }
        page.chord("s");
        assert_eq!(page.heard(), ["s down", "s up"]);
        page.reads("db", "b");
    }

    /// **A field that asks for the focus has it as it comes**, with all of its value selected, and
    /// asks once. A new one asks for itself.
    #[test]
    fn a_field_with_autofocus_has_the_keys_and_its_value_selected() {
        let mut page = Page::rename("Letter.docx");
        page.reads("Letter.docx", "Letter.docx");
        page.types("a");
        assert_eq!(page.heard(), ["input 5 a"]);
        page.clicks(page.place(BESIDE));
        page.commits(json!({"mutations": [sets("title", "x")]}));
        assert_eq!(page.field(), None);

        let gone = |id: u64| json!({"op": "remove", "id": id});
        page.commits(json!({"mutations": [gone(FIELD), gone(BESIDE)]}));
        page.shows(&[("value", "b"), ("autofocus", "false")]);
        assert_eq!(page.field(), None, "an app's `false`");
        page.commits(json!({"mutations": [sets("autofocus", "true")]}));
        page.reads("b", "b");
    }

    /// **A press beside a field takes the focus from it**, and the app is sent `blur` before the
    /// click. A press that began on the field and ended beside it does not.
    #[test]
    fn a_press_beside_a_field_is_a_blur() {
        let mut page = Page::rename("ab");
        let (field, beside) = (page.place(FIELD), page.place(BESIDE));
        page.button(ElementState::Pressed, field);
        page.button(ElementState::Released, beside);
        page.reads("ab", "");
        page.heard();
        page.clicks(beside);
        assert_eq!(page.heard(), ["Down", "blur 5 ", "click 6 "]);
        // On the desk, past every window.
        page.clicks(field);
        page.heard();
        page.clicks((1270.0, 790.0));
        assert_eq!((page.heard(), page.field()), (vec!["blur 5 ".into()], None));
    }

    /// **A paste is the field's, on one line, in place of what is selected**, and one that would
    /// make it longer than a field may be is left out. **So is composed text**: it is shown while it
    /// is composed and sent once it is committed, and no key reaches the field or the app meanwhile.
    #[test]
    fn a_paste_and_composed_text_go_into_the_field() {
        let mut page = Page::rename("ab");
        page.desk.app.clipboard = Box::new(Copied("one\ntwo".into()));
        page.chord("v");
        page.desk.app.clipboard = Box::new(Copied("x".repeat(FIELD_MOST)));
        page.chord("v");
        page.reads("onetwo", "");
        page.chord("a");
        page.reads("onetwo", "onetwo");
        assert_eq!(page.heard(), ["input 5 onetwo"]);

        page.types("a");
        page.heard();
        let asked = |page: &Page| page.desk.app.app_field.ime.is_some();
        page.ime(Ime::Preedit("か".into(), None));
        page.reads("aか", "");
        page.strikes(NamedKey::Enter);
        page.types("x");
        assert!(asked(&page), "with its caret hidden");
        assert_eq!(page.heard(), NONE);
        page.ime(Ime::Preedit(String::new(), None));
        page.ime(Ime::Commit("家".into()));
        page.reads("a家", "");
        assert_eq!(page.heard(), ["input 5 a家"]);
        page.clicks(page.place(BESIDE));
        assert!(!asked(&page));
    }

    /// **A card of Kotton's over the window takes every key**, and no field hears of it. The field
    /// has the keys again when the card has gone.
    #[test]
    fn nothing_typed_at_a_card_reaches_the_field_under_it() {
        let mut page = Page::rename("ab");
        page.desk.app.clipboard = Box::new(Copied("pasted".into()));
        for is_prompt in [true, false] {
            page.ime(Ime::Preedit("か".into(), None));
            let (raise, withdraw) = if is_prompt {
                let prompt = kotton_wire::PlatformPrompt::Unlock {
                    name: "Ana".into(),
                    refused: None,
                };
                let raise = KuidEvent::Prompt { id: 1, prompt };
                (raise, KuidEvent::PromptWithdraw { id: 1 })
            } else {
                let card = kotton_wire::DriveCard::New {
                    refused: None,
                    keepers: Vec::new(),
                };
                let (id, handle) = (1, page.app);
                let raise = KuidEvent::DriveCard { id, handle, card };
                (raise, KuidEvent::DriveCardWithdraw { id })
            };
            page.happens(raise);
            page.heard();
            let before = page.field().expect("a field under the card");
            assert!(!before.0.contains('か'), "what was composed is dropped");
            page.types("Letters");
            page.strikes(NamedKey::Backspace);
            page.ime(Ime::Enabled);
            page.ime(Ime::Preedit("sa".into(), None));
            page.ime(Ime::Commit("sam".into()));
            page.chord("v");
            assert_eq!(page.heard(), NONE);
            page.reads(&before.0, &before.1);
            page.happens(withdraw);
            page.types("c");
            page.reads(&format!("{}c", before.0), "");
            page.ime(Ime::Enabled);
        }
    }

    /// **What is typed reaches the app whose field it is and no other.** A field in a window behind
    /// has no keys, though it asks for the focus, and has them when its window comes to the front.
    #[test]
    fn a_field_has_the_keys_only_in_the_window_with_the_keyboard() {
        let mut page = Page::rename("ab");
        let behind = page.app;
        page.opens();
        let front = std::mem::replace(&mut page.app, behind);
        assert_eq!(page.heard(), ["blur 5 "]);
        page.app = front;
        page.shows(&[("value", "cd"), ("autofocus", "true")]);
        page.app = behind;
        for asks in ["false", "true"] {
            page.commits(json!({"mutations": [sets("autofocus", asks)]}));
        }
        page.types("y");
        assert_eq!(page.heard(), NONE);
        page.reads("y", "");
        page.happens(KuidEvent::Raise { handle: behind });
        page.heard();
        page.types("w");
        assert_eq!(page.heard(), ["input 5 w"]);
    }

    /// **Text composed in one field reaches no other.** A press into another app's field ends the
    /// composition, and that field has composed text of its own once the input method starts again.
    #[test]
    fn text_composed_in_one_field_reaches_no_other() {
        let mut page = Page::rename("ab");
        let first = page.app;
        page.opens();
        page.shows(&[("value", "cd")]);
        // Side by side, and the first has the keys.
        for layer in &mut page.desk.app.composited {
            let x = if layer.handle == first { 0.0 } else { 620.0 };
            layer.rect = layer.rect.with_origin((x, 0.0));
        }
        let second = std::mem::replace(&mut page.app, first);
        page.clicks(page.place(FIELD));
        page.ime(Ime::Preedit("か".into(), None));
        assert!(page.field().unwrap().0.contains('か'));
        page.app = second;
        page.clicks(page.place(FIELD));
        page.heard();
        page.ime(Ime::Commit("家".into()));
        page.reads("cd", "");
        assert_eq!(page.heard(), NONE);
        page.ime(Ime::Enabled);
        page.strikes(NamedKey::End);
        page.ime(Ime::Commit("家".into()));
        assert_eq!(page.heard(), ["input 5 cd家"]);
    }

    /// **A key belongs to where it went down.** One held as the field came types nothing into it,
    /// and one held as the field went is not typed at the app.
    #[test]
    fn a_held_key_does_not_cross_into_a_field_or_out_of_it() {
        use ElementState::{Pressed, Released};
        let r = || Key::Character("r".into());
        let mut page = Page::rename("ab");
        page.clicks(page.place(BESIDE));
        page.heard();
        page.key(r(), Pressed, false);
        for asks in ["false", "true"] {
            page.commits(json!({"mutations": [sets("autofocus", asks)]}));
        }
        page.key(r(), Pressed, true);
        page.key(r(), Released, false);
        page.reads("ab", "ab");
        assert_eq!(page.heard(), ["r down", "r down", "r up"]);

        page.key(r(), Pressed, false);
        page.key(r(), Pressed, true);
        assert_eq!(page.heard(), ["input 5 r", "input 5 rr"]);
        page.commits(json!({"mutations": [{"op": "remove", "id": FIELD}]}));
        page.key(r(), Pressed, true);
        page.key(r(), Released, false);
        assert_eq!(page.heard(), NONE);
    }

    /// Not a password, which would be drawn as it is, and not one that cannot be typed into.
    #[test]
    fn what_is_not_a_field_leaves_the_keys_to_the_app() {
        for (name, value) in [("type", "password"), ("disabled", "true"), ("readonly", "")] {
            let mut page = Page::rename("ab");
            page.commits(json!({"mutations": [sets(name, value)]}));
            page.heard();
            page.types("x");
            assert_eq!(page.heard(), ["x down", "x up"], "{name}");
        }
    }
}
