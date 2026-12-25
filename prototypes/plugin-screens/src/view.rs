//! Draws what a plugin wants to show, and tells it what a person does.

use std::time::Instant;

use futures::StreamExt;
use gpui::prelude::*;
use gpui::{
    AnyElement, Context, ElementId, Font, FontWeight, MouseButton, Refineable, SharedString,
    StrikethroughStyle, StyledText, TextRun, UnderlineStyle, WeakEntity, Window, div, px, rgb,
};
use serde_json::{Value, json};

use crate::engine::{Ask, Engine, Tell};
use crate::style::WordStyle;
use crate::tree::{Kind, NodeId, Props, Tree};

/// Of React Native for the web.
const FONT_SIZE: f32 = 14.;

/// What a plugin asks of the app around it.
pub trait Host: 'static {
    /// An error reaches the plugin as a rejected promise.
    fn call(&mut self, name: &str, input: &Value, cx: &mut Context<Self>) -> Result<(), String>
    where
        Self: Sized;
}

pub struct Plugin {
    engine: Engine,
    tree: Tree,
    /// Why it ended, if it did.
    stopped: Option<String>,
    /// Clicks whose result is not on screen yet, for measuring.
    clicked: Option<Instant>,
    /// Clicks that the plugin has answered, with a new tree or a wish.
    answered: Option<Instant>,
}

impl Plugin {
    pub fn start<H: Host>(
        id: &str,
        bundle: String,
        state: String,
        host: WeakEntity<H>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (engine, mut told) = Engine::start(id.into(), bundle, state);
        cx.spawn(async move |this, cx| {
            while let Some(tell) = told.next().await {
                if let Tell::Call { call, name, input } = tell {
                    let done = host.update(cx, |host, cx| host.call(&name, &input, cx));
                    let error = done
                        .unwrap_or_else(|_| Err("The app is closing".into()))
                        .err();
                    if this
                        .update(cx, |this, cx| {
                            this.engine.ask(Ask::Answer { call, error });
                            this.answer_click(cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                } else if this.update(cx, |this, cx| this.hear(tell, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            engine,
            tree: Tree::default(),
            stopped: None,
            clicked: None,
            answered: None,
        }
    }

    pub fn ask(&self, ask: Ask) {
        self.engine.ask(ask);
    }

    fn hear(&mut self, tell: Tell, cx: &mut Context<Self>) {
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
            }
            Tell::Commit(changes) => {
                for change in changes {
                    self.tree.apply(change);
                }
                self.answer_click(cx);
                cx.notify();
            }
            Tell::Log { level, text } => eprintln!("[{level}] {text}"),
            Tell::Stopped(reason) => {
                eprintln!("the plugin was stopped: {reason}");
                self.stopped = Some(reason);
                cx.notify();
            }
            Tell::Call { .. } => {}
        }
    }

    fn answer_click(&mut self, cx: &mut Context<Self>) {
        if let Some(clicked) = self.clicked.take() {
            eprintln!(
                "click to answer: {:.2} ms",
                clicked.elapsed().as_secs_f64() * 1e3
            );
            self.answered = Some(clicked);
            cx.notify();
        }
    }

    fn send(&mut self, node: NodeId, name: &'static str, event: Value) {
        if name == "onPress" {
            self.clicked = Some(Instant::now());
        }
        self.engine.ask(Ask::Event { node, name, event });
    }
}

/// One place in the app where a plugin draws.
pub struct Surface {
    plugin: gpui::Entity<Plugin>,
    name: String,
    /// The click that the next frame answers.
    clicked: Option<Instant>,
}

impl Surface {
    pub fn new(plugin: gpui::Entity<Plugin>, name: &str, cx: &mut Context<Self>) -> Self {
        cx.observe(&plugin, |this, plugin, cx| {
            // The frame that this asks for shows the result of the click.
            this.clicked = plugin
                .update(cx, |plugin, _| plugin.answered.take())
                .or(this.clicked);
            cx.notify();
        })
        .detach();
        Self {
            plugin,
            name: name.into(),
            clicked: None,
        }
    }
}

impl Render for Surface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(clicked) = self.clicked.take() {
            window.on_next_frame(move |_, _| {
                eprintln!(
                    "click to the frame after: {:.2} ms",
                    clicked.elapsed().as_secs_f64() * 1e3
                );
            });
        }
        let plugin = self.plugin.read(cx);
        let content = div().size_full().flex().flex_col();
        if let Some(reason) = &plugin.stopped {
            return content.child(missing(&format!("The plugin was stopped: {reason}").into()));
        }
        let painter = Painter {
            plugin: &self.plugin,
            tree: &plugin.tree,
            window,
        };
        let root = plugin
            .tree
            .root(&self.name)
            .and_then(|root| plugin.tree.node(root));
        content.children(
            root.into_iter()
                .flat_map(|root| &root.children)
                .filter_map(|id| painter.draw(*id)),
        )
    }
}

struct Painter<'a> {
    plugin: &'a gpui::Entity<Plugin>,
    tree: &'a Tree,
    window: &'a Window,
}

impl Painter<'_> {
    fn draw(&self, id: NodeId) -> Option<AnyElement> {
        let node = self.tree.node(id)?;
        if node.hidden {
            return None;
        }
        Some(match node.kind.as_ref()? {
            Kind::View(props) => {
                let children: Vec<_> = node
                    .children
                    .iter()
                    .filter_map(|child| self.draw(*child))
                    .collect();
                self.react(id, props, div().children(children))
            }
            Kind::Text(props) => self.react(id, props, self.text(id, props)),
            // The renderer has complained about it.
            Kind::Words(words) => words.clone().into_any_element(),
            Kind::Missing(name) => missing(name).into_any_element(),
        })
    }

    /// Gives an element its style and what it listens to.
    fn react(&self, id: NodeId, props: &Props, mut element: gpui::Div) -> AnyElement {
        element.style().refine(&props.style.layout);
        let events = props.events;
        let listens = events.press
            || events.press_in
            || events.press_out
            || events.hover_in
            || events.hover_out;
        if !listens && props.role.is_none() {
            return element.into_any_element();
        }
        let send = |name: &'static str| {
            let plugin = self.plugin.clone();
            move |cx: &mut gpui::App| {
                plugin.update(cx, |plugin, _| plugin.send(id, name, json!({})))
            }
        };
        let mut element = element.id(ElementId::NamedInteger("node".into(), id.0.into()));
        if let Some(role) = props.role {
            element = element.role(role);
        }
        if let Some(label) = &props.label {
            element = element.aria_label(label.clone());
        }
        if props.disabled {
            return element.into_any_element();
        }
        if props.pressable {
            element = element.cursor_pointer();
        }
        if events.press {
            let send = send("onPress");
            element = element.on_click(move |_, _, cx| {
                cx.stop_propagation();
                send(cx);
            });
        }
        if events.press_in {
            let send = send("onPressIn");
            element = element.on_mouse_down(MouseButton::Left, move |_, _, cx| send(cx));
        }
        if events.press_out {
            let (inside, outside) = (send("onPressOut"), send("onPressOut"));
            element = element
                .on_mouse_up(MouseButton::Left, move |_, _, cx| inside(cx))
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| outside(cx));
        }
        if events.hover_in || events.hover_out {
            let (enter, leave) = (send("onHoverIn"), send("onHoverOut"));
            element = element.on_hover(move |over, _, cx| match over {
                true if events.hover_in => enter(cx),
                false if events.hover_out => leave(cx),
                _ => {}
            });
        }
        element.into_any_element()
    }

    /// A text and the texts inside it are one run of words that wrap together.
    fn text(&self, id: NodeId, props: &Props) -> gpui::Div {
        let mut words = String::new();
        let mut runs = Vec::new();
        self.gather(id, &props.style.words, &mut words, &mut runs);
        let style = &props.style.words;
        let size = style.size.unwrap_or(px(FONT_SIZE));
        let line = style.line_height.unwrap_or_else(|| {
            // As a browser does where no height is given.
            let system = self.window.text_system();
            let font = system.resolve_font(&font(style));
            system.ascent(font, size).round() + system.descent(font, size).abs().round()
        });
        let mut element = div().text_size(size).line_height(line);
        if let Some(align) = style.align {
            element = element.text_align(align);
        }
        element = match props.lines {
            Some(1) => element.truncate(),
            Some(lines) => element.line_clamp(lines).text_ellipsis(),
            None => element,
        };
        element.child(StyledText::new(words).with_runs(runs))
    }

    fn gather(&self, id: NodeId, style: &WordStyle, words: &mut String, runs: &mut Vec<TextRun>) {
        for child in self
            .tree
            .node(id)
            .into_iter()
            .flat_map(|node| &node.children)
        {
            let Some(node) = self.tree.node(*child).filter(|node| !node.hidden) else {
                continue;
            };
            match &node.kind {
                Some(Kind::Words(more)) => {
                    words.push_str(more);
                    let color = style.color.unwrap_or_else(gpui::black);
                    let thickness = px(1.);
                    runs.push(TextRun {
                        len: more.len(),
                        font: font(style),
                        color,
                        background_color: style.background,
                        underline: (style.underline == Some(true)).then(|| UnderlineStyle {
                            thickness,
                            ..Default::default()
                        }),
                        strikethrough: (style.strike == Some(true)).then(|| StrikethroughStyle {
                            thickness,
                            ..Default::default()
                        }),
                    });
                }
                Some(Kind::Text(props)) => {
                    let inner = props.style.words.over(style);
                    if inner.size != style.size {
                        eprintln!("[unsupported] a text of another size inside a text");
                    }
                    self.gather(*child, &inner, words, runs);
                }
                _ => eprintln!("[unsupported] something other than text inside a text"),
            }
        }
    }
}

fn font(style: &WordStyle) -> Font {
    Font {
        family: style
            .family
            .clone()
            .unwrap_or_else(|| ".SystemUIFont".into()),
        weight: style.weight.unwrap_or(FontWeight::NORMAL),
        style: style.style.unwrap_or_default(),
        ..gpui::font(".SystemUIFont")
    }
}

fn missing(name: &SharedString) -> gpui::Div {
    div()
        .p_2()
        .border_1()
        .border_dashed()
        .border_color(rgb(0xcc3333))
        .text_color(rgb(0xcc3333))
        .child(name.clone())
}
