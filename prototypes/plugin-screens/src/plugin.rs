//! A running plugin, as the window sees it: what it wants to show, and what has to outlive a frame.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use futures::StreamExt;
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, Pixels, Point,
    ScrollHandle, Size, Subscription, WeakEntity, Window, point, px,
};
use paseo_ui::names::Name;
use paseo_ui::text_field::{Kind as FieldKind, TextField, TextFieldEvent};
use serde_json::{Value, json};

use crate::engine::{Ask, Engine, Handled, Tell};
use crate::tree::{Change, Input, Kind, NodeId, Props, Tree};

/// What a plugin asks of the app around it.
pub trait Host: 'static {
    /// The plugin gets the answer as a promise.
    fn call(&mut self, name: &str, input: &Value, cx: &mut Context<Self>) -> Result<Value, String>
    where
        Self: Sized;
}

/// What lives longer than a frame.
pub enum Kept {
    Field(Field),
    Scroll(ScrollHandle),
    /// What is over the window has the keyboard.
    Overlay(FocusHandle),
}

pub struct Field {
    pub field: Entity<TextField>,
    /// How often the user has changed the text.
    edits: u32,
    _heard: Subscription,
}

/// What a node was like when the plugin was told last.
#[derive(Default, Clone, Copy, PartialEq)]
pub struct Told {
    pub place: Option<Bounds<Pixels>>,
    pub scrolled: Point<Pixels>,
    pub content: Size<Pixels>,
}

/// When what happened to the last event that is measured.
#[derive(Debug, Clone, Copy)]
pub struct Answered {
    /// The plugin's side got it from the window.
    pub sent: Instant,
    pub handled: Handled,
    /// The window has taken over what it changed.
    pub heard: Instant,
}

/// Where each node is, for tests and measurements.
pub type Places = Rc<RefCell<HashMap<NodeId, Bounds<Pixels>>>>;

pub struct Plugin {
    engine: Engine,
    pub tree: Tree,
    pub kept: HashMap<NodeId, Kept>,
    pub told: HashMap<NodeId, Told>,
    /// Why it ended, if it did.
    pub stopped: Option<String>,
    pub is_loaded: bool,
    sent: Option<Instant>,
    pub answered: Option<Answered>,
    /// All that it logged, without what only says that it was loaded.
    pub log: Vec<(String, String)>,
    pub memory: i64,
    /// Filled while somebody wants to know.
    pub places: Option<Places>,
}

impl Plugin {
    pub fn start<H: Host>(
        id: &str,
        bundle: String,
        state: String,
        host: WeakEntity<H>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (engine, mut told) = Engine::start(id.into(), bundle, state);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(tell) = told.next().await {
                let heard = if let Tell::Call { call, name, input } = tell {
                    let result = if name == "copyText" {
                        let text = input["text"].as_str().unwrap_or_default().to_owned();
                        cx.update(|_, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                            Ok(Value::Null)
                        })
                    } else {
                        host.update(cx, |host, cx| host.call(&name, &input, cx))
                    };
                    let result = result.unwrap_or_else(|_| Err("The app is closing".into()));
                    this.update(cx, |this, _| this.ask(Ask::Answer { call, result }))
                } else {
                    this.update_in(cx, |this, window, cx| this.hear(tell, window, cx))
                };
                if heard.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            engine,
            tree: Tree::default(),
            kept: HashMap::new(),
            told: HashMap::new(),
            stopped: None,
            is_loaded: false,
            sent: None,
            answered: None,
            log: Vec::new(),
            memory: 0,
            places: None,
        }
    }

    pub fn ask(&self, ask: Ask) {
        self.engine.ask(ask);
    }

    fn hear(&mut self, tell: Tell, window: &mut Window, cx: &mut Context<Self>) {
        match tell {
            Tell::Loaded {
                added,
                took,
                memory,
            } => {
                eprintln!(
                    "loaded in {took:?}, with {} KB in use: {added}",
                    memory / 1024
                );
                self.is_loaded = true;
            }
            Tell::Commit(changes) => {
                for change in changes {
                    self.change(change, window, cx);
                }
                self.focus_new(window, cx);
                cx.notify();
            }
            Tell::Handled(handled) => {
                if let Some(sent) = self.sent.take_if(|_| handled.name == "onPress") {
                    let heard = Instant::now();
                    self.answered = Some(Answered {
                        sent,
                        handled,
                        heard,
                    });
                }
            }
            Tell::Weighs(size) => self.memory = size,
            Tell::Log { level, text } => {
                eprintln!("[{level}] {text}");
                self.log.push((level, text));
            }
            Tell::Stopped(reason) => {
                eprintln!("the plugin was stopped: {reason}");
                self.stopped = Some(reason);
                self.kept.clear();
                cx.notify();
            }
            Tell::Call { .. } => {}
        }
    }

    fn change(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        match change {
            Change::Do {
                node,
                command,
                input,
            } => return self.command(node, &command, &input, window, cx),
            Change::Set(id, ref kind) if !self.kept.contains_key(&id) => {
                let kept = match &**kind {
                    Kind::Input(props, input) => {
                        Some(Kept::Field(Self::field(id, props, input, window, cx)))
                    }
                    Kind::Scroll { .. } => Some(Kept::Scroll(ScrollHandle::new())),
                    Kind::Overlay => Some(Kept::Overlay(cx.focus_handle())),
                    _ => None,
                };
                if let Some(kept) = kept {
                    self.kept.insert(id, kept);
                }
            }
            Change::Set(id, ref kind) => {
                if let Kind::Input(props, input) = &**kind
                    && let Some(Kept::Field(kept)) = self.kept.get(&id)
                {
                    kept.field.update(cx, |field, cx| {
                        field.set_kind(field_kind(props, input), cx);
                        field.set_disabled(props.disabled, cx);
                    });
                }
            }
            _ => {}
        }
        let removes = matches!(change, Change::Remove { .. } | Change::Clear(_));
        self.tree.apply(change);
        if removes {
            self.kept.retain(|id, _| self.tree.node(*id).is_some());
            self.told.retain(|id, _| self.tree.node(*id).is_some());
        }
    }

    /// What was just added and wants the keyboard gets it. The innermost one wins.
    fn focus_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let new: Vec<_> = self
            .kept
            .keys()
            .filter(|id| !self.told.contains_key(id))
            .copied()
            .collect();
        let mut wanted = None;
        for id in new {
            self.told.insert(id, Told::default());
            match (
                self.kept.get(&id),
                self.tree.node(id).map(|node| &node.kind),
            ) {
                (Some(Kept::Overlay(focus)), _) if wanted.is_none() => {
                    wanted = Some(focus.clone());
                }
                (Some(Kept::Field(kept)), Some(Some(Kind::Input(_, input))))
                    if input.takes_focus =>
                {
                    wanted = Some(kept.field.focus_handle(cx));
                }
                _ => {}
            }
        }
        if let Some(focus) = wanted {
            focus.focus(window, cx);
        }
    }

    fn field(
        id: NodeId,
        props: &Props,
        input: &Input,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Field {
        let label = props
            .label
            .clone()
            .unwrap_or_else(|| input.placeholder.clone());
        let (keys, plugin) = (input.keys.clone(), cx.weak_entity());
        let hears_keys = props.events.key;
        let field = cx.new(|cx| {
            let name = Name::of("plugin-field", id.0);
            let mut field = TextField::new(name, label, field_kind(props, input), window, cx)
                .on_key(move |key, _, cx| {
                    if !hears_keys {
                        return false;
                    }
                    let event = json!({ "key": key.key });
                    plugin
                        .update(cx, |plugin, _| plugin.send(id, "onKey", event))
                        .ok();
                    keys.contains(&key.key)
                });
            if let Some(text) = &input.first_text {
                field.set_text(text, window, cx);
            }
            field.set_disabled(props.disabled, cx);
            field
        });
        let heard = cx.subscribe(&field, move |this, field, event, cx| match event {
            TextFieldEvent::Changed => {
                let Some(Kept::Field(kept)) = this.kept.get_mut(&id) else {
                    return;
                };
                kept.edits += 1;
                let event = json!({ "text": field.read(cx).text(), "count": kept.edits });
                this.send(id, "onEdit", event);
            }
            TextFieldEvent::Return => this.send(id, "onReturn", json!({})),
            TextFieldEvent::Focused => this.send(id, "onFocus", json!({})),
            TextFieldEvent::Blurred => this.send(id, "onBlur", json!({})),
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        });
        Field {
            field,
            edits: 0,
            _heard: heard,
        }
    }

    fn command(
        &mut self,
        id: NodeId,
        command: &str,
        input: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (self.kept.get(&id), command) {
            (Some(Kept::Field(kept)), "setText") => {
                let edits = input["count"].as_u64().map(|count| count as u32);
                let text = input["text"].as_str().unwrap_or_default();
                // The plugin has not seen the last edit yet. It will, and then it says again what it wants.
                if edits.is_some_and(|edits| edits != kept.edits) {
                    return;
                }
                kept.field.update(cx, |field, cx| {
                    if field.text() != text && !field.is_composing() {
                        field.set_text(text, window, cx);
                    }
                });
            }
            (Some(Kept::Field(kept)), "focus") => {
                kept.field.read(cx).focus_handle(cx).focus(window, cx)
            }
            (Some(Kept::Field(_)), "blur") => window.blur(cx),
            (Some(Kept::Scroll(scroll)), "scrollToEnd") => scroll.scroll_to_bottom(),
            (Some(Kept::Scroll(scroll)), "scrollTo") => {
                let to = |name: &str| px(-input[name].as_f64().unwrap_or_default() as f32);
                scroll.set_offset(point(to("x"), to("y")));
            }
            _ => eprintln!("[unsupported] ref.{command}"),
        }
    }

    pub fn send(&mut self, node: NodeId, name: &'static str, event: Value) {
        if name == "onPress" {
            self.sent = Some(Instant::now());
        }
        self.engine.ask(Ask::Event { node, name, event });
    }

    /// Tells the plugin where something is and how far it is scrolled, if that is new.
    pub fn tell_place(&mut self, id: NodeId, now: Told) {
        let Some(Some(Kind::View(props) | Kind::Text(props) | Kind::Scroll { props, .. })) =
            self.tree.node(id).map(|node| &node.kind)
        else {
            return;
        };
        let events = props.events;
        let before = self.told.insert(id, now).unwrap_or_default();
        if events.layout && before.place != now.place {
            self.send(
                id,
                "onLayout",
                json!({ "nativeEvent": { "layout": now.place.map(rect) } }),
            );
        }
        if events.content_size && before.content != now.content {
            self.send(id, "onContentSizeChange", area(now.content));
        }
        if events.scroll && before.place.is_some() && before.scrolled != now.scrolled {
            let event = json!({
                "contentOffset": { "x": f32::from(now.scrolled.x), "y": f32::from(now.scrolled.y) },
                "contentSize": area(now.content),
                "layoutMeasurement": now.place.map(|place| area(place.size)),
            });
            self.send(id, "onScroll", event);
        }
    }
}

fn rect(place: Bounds<Pixels>) -> Value {
    json!({
        "x": f32::from(place.origin.x), "y": f32::from(place.origin.y),
        "width": f32::from(place.size.width), "height": f32::from(place.size.height),
    })
}

fn area(size: Size<Pixels>) -> Value {
    json!({ "width": f32::from(size.width), "height": f32::from(size.height) })
}

/// About as high as the number of lines that fit into a box without a height.
const MOST: Pixels = px(10_000.);

fn field_kind(props: &Props, input: &Input) -> FieldKind {
    if input.is_secret {
        FieldKind::Secret { is_revealed: false }
    } else if input.has_lines {
        let rows = props.lines.unwrap_or(1) as f32;
        FieldKind::Lines {
            least: px(17.) * rows,
            most: MOST,
        }
    } else {
        FieldKind::Line
    }
}

/// Whether a plugin draws something on this surface.
pub fn draws(plugin: &Entity<Plugin>, surface: &str, cx: &App) -> bool {
    let tree = &plugin.read(cx).tree;
    let root = tree.root(surface).and_then(|root| tree.node(root));
    root.is_some_and(|root| !root.children.is_empty())
}
