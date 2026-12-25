//! A small stand-in for the app around a plugin: as much of it as the plugins here need.

use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, Pixels, Point, SharedString, Task, Window, deferred, div, point, px, svg,
};
use paseo_ui::theme::ActiveTheme;
use serde_json::{Map, Value, json};

use crate::chat::Chat;
use crate::engine::Ask;
use crate::icons;
use crate::plugin::{Host, Plugin};
use crate::timed::{Frames, timed};
use crate::view::Surface;
use crate::words;

/// What a plugin shows, and where.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// A screen or a panel, so far below the window's top.
    Screen { kind: String, id: String, top: f32 },
    /// The controls in a composer.
    Composer,
    /// The rows of a chat.
    Chat,
}

impl Place {
    /// `<kind>:<id>`, `composer` or `chat`.
    pub fn read(name: &str) -> Self {
        match name.split_once(':') {
            Some((kind, id)) => Self::Screen {
                kind: kind.into(),
                id: id.into(),
                top: if kind == "addWorkspacePanel" {
                    72.
                } else {
                    36.
                },
            },
            None if name == "chat" => Self::Chat,
            None => Self::Composer,
        }
    }
}

pub struct Desk {
    pub plugin: Entity<Plugin>,
    pub chat: Entity<Chat>,
    place: Place,
    sidebar: Entity<Surface>,
    main: Entity<Surface>,
    /// What stands above the composer.
    pills: Entity<Surface>,
    /// Over the rest, once the plugin has opened it.
    panel: Entity<Surface>,
    has_panel: bool,
    /// The agent's composer can be used.
    pub is_focused: bool,
    pub prompt: String,
    pub metadata: Map<String, Value>,
    /// What the plugin's server would answer, by the name of the question.
    answers: Map<String, Value>,
    /// What the plugin sent to the agent.
    pub sent: Vec<String>,
    screen: Option<String>,
    toast: Option<Toast>,
    /// How often the app's own button was pressed.
    pub presses: usize,
    /// How long each frame took, while somebody wants to know.
    pub frames: Option<Frames>,
}

struct Toast {
    message: SharedString,
    variant: String,
    _end: Task<()>,
}

/// How high the title and the tabs of a workspace are.
const TABS: Pixels = px(72.);
/// How long Paseo shows one.
const TOAST: Duration = Duration::from_millis(2200);

impl Desk {
    pub fn new(
        bundle: String,
        place: Place,
        answers: Map<String, Value>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let is_focused = place != Place::Composer;
        let screen = match &place {
            Place::Screen { id, .. } => Some(id.clone()),
            _ => None,
        };
        let metadata = Map::new();
        let state = state(!is_focused, "", &metadata, screen.as_deref(), cx);
        let host = cx.weak_entity();
        let plugin = cx.new(|cx| Plugin::start("plugin", bundle, state, host, window, cx));
        let mount = |surface: &str, kind: &str, id: Option<String>| {
            plugin.read(cx).ask(Ask::Mount {
                surface: surface.into(),
                kind: kind.into(),
                id,
            });
        };
        match &place {
            Place::Screen { kind, id, .. } => {
                mount("sidebar", "addSidebarHeaderItem", None);
                mount("main", kind, Some(id.clone()));
            }
            Place::Composer => {
                mount("main", "addComposerItem", None);
                mount("pills", "addComposerPill", None);
            }
            Place::Chat => {}
        }
        let lie: fn(gpui::Div) -> gpui::Div = match place {
            Place::Composer => |div| div.gap_1().items_center(),
            _ => |div| div.flex_col().size_full(),
        };
        Self {
            sidebar: cx.new(|cx| Surface::new(plugin.clone(), "sidebar", |div| div.flex_col(), cx)),
            pills: cx.new(|cx| Surface::new(plugin.clone(), "pills", |div| div.gap_2(), cx)),
            panel: cx.new(|cx| {
                let whole = |div: gpui::Div| div.flex_col().size_full();
                Surface::new(plugin.clone(), "panel", whole, cx)
            }),
            has_panel: false,
            main: cx.new(|cx| Surface::new(plugin.clone(), "main", lie, cx)),
            chat: cx.new(|cx| Chat::new(Some(plugin.clone()), cx)),
            plugin,
            place,
            is_focused: !is_focused,
            prompt: String::new(),
            metadata,
            answers,
            sent: Vec::new(),
            screen,
            toast: None,
            presses: 0,
            frames: None,
        }
    }

    /// The agent gets the focus, or loses it.
    pub fn focus_agent(&mut self, is_focused: bool, cx: &mut Context<Self>) {
        self.is_focused = is_focused;
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        let state = state(
            self.is_focused,
            &self.prompt,
            &self.metadata,
            self.screen.as_deref(),
            cx,
        );
        self.plugin.read(cx).ask(Ask::Update(state));
        cx.notify();
    }

    fn show_toast(&mut self, input: &Value, cx: &mut Context<Self>) {
        let Some(message) = input["message"].as_str() else {
            self.toast = None;
            return cx.notify();
        };
        let wait = cx.background_executor().timer(TOAST);
        let end = cx.spawn(async move |desk, cx| {
            wait.await;
            let _ = desk.update(cx, |desk, cx| {
                desk.toast = None;
                cx.notify();
            });
        });
        self.toast = Some(Toast {
            message: message.to_owned().into(),
            variant: input["variant"].as_str().unwrap_or("default").into(),
            _end: end,
        });
        cx.notify();
    }
}

/// What a plugin knows about the app, as JSON.
pub fn state(
    is_focused: bool,
    prompt: &str,
    metadata: &Map<String, Value>,
    screen: Option<&str>,
    cx: &App,
) -> String {
    let theme = cx.theme();
    let (colors, sizes) = (&theme.colors, &theme.font_sizes);
    let signals = &colors.signals;
    json!({
        "compact": false,
        "host": { "id": "prototype", "label": "Prototype" },
        "screen": screen,
        "theme": {
            "colors": {
                "surface0": colors.surface0.to_string(),
                "surface1": colors.surface1.to_string(),
                "surface2": colors.surface2.to_string(),
                "border": colors.border.to_string(),
                "foreground": colors.foreground.to_string(),
                "foregroundMuted": colors.foreground_muted.to_string(),
                "accent": colors.accent.to_string(),
                "accentForeground": colors.accent_foreground.to_string(),
                "statusSuccess": signals.status_success.to_string(),
                "statusWarning": signals.status_warning.to_string(),
                "statusDanger": signals.status_danger.to_string(),
            },
            "fontSize": {
                "sm": f32::from(sizes.sm), "base": f32::from(sizes.base), "lg": f32::from(sizes.lg),
                "xl": f32::from(sizes.xl), "2xl": f32::from(sizes.xl2), "3xl": f32::from(sizes.xl3),
                "4xl": f32::from(sizes.xl4), "content": f32::from(sizes.content), "code": f32::from(sizes.code),
            },
        },
        // What Paseo's own components need beyond a plugin's theme.
        "colors": {
            "surface0": colors.surface0.to_string(), "surface1": colors.surface1.to_string(),
            "surface2": colors.surface2.to_string(), "surfaceSidebarHover": colors.surface_sidebar_hover.to_string(),
            "border": colors.border.to_string(), "borderAccent": colors.border_accent.to_string(),
            "foreground": colors.foreground.to_string(), "foregroundMuted": colors.foreground_muted.to_string(),
            // Tailwind's blue 400, which marks a control that is on.
            "blue": "#60a5fa",
        },
        "agents": [{ "id": "agent", "hostId": "prototype", "cwd": "/repo", "workspaceId": "workspace", "title": "Plugin" }],
        "composer": is_focused.then(|| json!({
            "context": "agent",
            "prompt": prompt,
            "attachments": [],
            "agent": {
                "provider": "mock", "model": null, "mode": null, "thinking": null, "options": {},
                "metadata": metadata,
            },
        })),
    })
    .to_string()
}

impl Host for Desk {
    fn call(&mut self, name: &str, input: &Value, cx: &mut Context<Self>) -> Result<Value, String> {
        let text = input["text"].as_str().unwrap_or_default();
        match name {
            "toast" => {
                self.show_toast(input, cx);
                return Ok(Value::Null);
            }
            "rpc" => {
                let name = input["name"].as_str().unwrap_or_default();
                let key = format!("{name} {}", input["input"]);
                let answer = self.answers.get(&key).or_else(|| self.answers.get(name));
                return answer
                    .cloned()
                    .ok_or_else(|| format!("The prototype has no answer for {key}"));
            }
            "agent.send" => {
                self.sent.push(text.into());
                return Ok(json!({}));
            }
            "openScreen" => {
                self.screen = input["screenId"].as_str().map(Into::into);
            }
            "openPanel" => {
                self.plugin.read(cx).ask(Ask::Mount {
                    surface: "panel".into(),
                    kind: "addWorkspacePanel".into(),
                    id: input["id"].as_str().map(Into::into),
                });
                self.has_panel = true;
            }
            "openAgent" => self.has_panel = false,
            "composer.setPrompt" => self.prompt = text.into(),
            "composer.insertText" => self.prompt.push_str(text),
            "composer.focus" => return Ok(Value::Null),
            "composer.setMetadata" => {
                for (key, value) in input["patch"].as_object().into_iter().flatten() {
                    if value.is_null() {
                        self.metadata.remove(key);
                    } else {
                        self.metadata.insert(key.clone(), value.clone());
                    }
                }
            }
            _ => {
                eprintln!("[unsupported] the app can't do {name}");
                return Err(format!("The prototype can't do {name}"));
            }
        }
        self.changed(cx);
        Ok(Value::Null)
    }
}

impl Render for Desk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let begun = Instant::now();
        let colors = &cx.theme().colors;
        let sidebar = div()
            .w(px(320.))
            .h_full()
            .flex_none()
            .pt(px(36.))
            .bg(colors.surface_sidebar)
            .border_r_1()
            .border_color(colors.border)
            .child(self.sidebar.clone())
            .when(self.frames.is_some(), |sidebar| {
                sidebar.child(self.button(cx))
            });
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col();
        let main = match &self.place {
            _ if self.has_panel => main
                .child(div().h(TABS).flex_none())
                .child(div().flex_1().min_h_0().child(self.panel.clone())),
            Place::Screen { top, .. } => main
                .child(div().h(px(*top)).flex_none())
                .child(div().flex_1().min_h_0().child(self.main.clone())),
            Place::Composer => main
                .child(div().flex_1())
                .child(div().mx_4().mb(px(10.)).flex().child(self.pills.clone()))
                .child(self.composer(cx)),
            Place::Chat => main.pt(px(88.)).child(self.chat.clone()),
        };
        let whole = div()
            .size_full()
            .relative()
            .flex()
            .bg(colors.surface0)
            .text_color(colors.foreground)
            .font_family(words::family())
            .text_size(px(14.))
            .child(sidebar)
            .child(main)
            .children(self.toast.as_ref().map(|toast| {
                // Above dialogs, too.
                deferred(draw_toast(toast, cx)).with_priority(5)
            }));
        match &self.frames {
            Some(frames) => timed(begun, frames.clone(), whole).into_any_element(),
            None => whole.into_any_element(),
        }
    }
}

/// Where the app's own button is.
pub const BUTTON: Point<Pixels> = point(px(100.), px(300.));

impl Desk {
    /// A button of the app itself that does the same as the one of `measure/probe.js`.
    fn button(&self, cx: &Context<Self>) -> gpui::Div {
        let button = div()
            .id("own")
            .p(px(10.))
            .rounded(px(8.))
            .border_1()
            .on_click(cx.listener(|this, _, _, cx| {
                this.presses += 1;
                cx.notify();
            }))
            .child("Count");
        let button = div()
            .child(button)
            .child(format!("Counted {}", self.presses));
        button
            .absolute()
            .left(px(20.))
            .top(BUTTON.y - px(18.))
            .w(px(200.))
    }

    /// The controls of the app itself are left out.
    fn composer(&self, cx: &Context<Self>) -> gpui::Div {
        let colors = &cx.theme().colors;
        div()
            .mx_4()
            .mb_4()
            .min_h(px(116.))
            .p_4()
            .pb(px(12.))
            .flex()
            .flex_col()
            .justify_between()
            .gap_4()
            .rounded(px(16.))
            .border_1()
            .border_color(colors.border_accent)
            .bg(colors.surface1)
            .child(self.prompt.clone())
            .child(div().ml(px(318.5)).child(self.main.clone()))
    }
}

fn draw_toast(toast: &Toast, cx: &App) -> gpui::Div {
    let colors = &cx.theme().colors;
    let (icon, color) = match toast.variant.as_str() {
        "success" => (Some("CircleCheck"), colors.border),
        "error" => (Some("CircleAlert"), colors.destructive),
        _ => (None, colors.border),
    };
    let icon = icon.and_then(|name| icons::svg(name, 1.5));
    div()
        .absolute()
        .top(px(44.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(px(16.))
                .border_1()
                .border_color(color)
                .bg(colors.surface0)
                .children(icon.map(|icon| {
                    svg()
                        .data(&icon)
                        .size(px(18.))
                        .text_color(colors.foreground)
                }))
                .child(div().line_height(px(16.)).child(toast.message.clone())),
        )
}
