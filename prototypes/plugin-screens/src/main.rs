//! Shows a plugin's screen in a window, beside a small stand-in for the app around it.
//!
//!   plugin-screens <bundle> [<kind>:<id>]

mod engine;
mod style;
mod tree;
mod view;

use gpui::prelude::*;
use gpui::{App, Bounds, Context, Entity, Window, WindowBounds, WindowOptions, div, px, size};
use paseo_ui::theme::{self, ActiveTheme, Preference, ThemeName};
use serde_json::{Map, Value, json};

use crate::engine::Ask;
use crate::view::{Host, Plugin, Surface};

/// As much of the app as a plugin about composers needs.
struct Desk {
    plugin: Option<Entity<Plugin>>,
    surface: Option<Entity<Surface>>,
    focused: bool,
    prompt: String,
    metadata: Map<String, Value>,
}

impl Desk {
    fn state(&self, cx: &App) -> String {
        let theme = cx.theme();
        let (colors, sizes) = (&theme.colors, &theme.font_sizes);
        let signals = &colors.signals;
        json!({
            "compact": false,
            "host": { "id": "prototype", "label": "Prototype" },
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
            "composer": self.focused.then(|| json!({
                "context": "agent",
                "prompt": self.prompt,
                "attachments": [],
                "agent": {
                    "provider": "mock", "model": null, "mode": null, "thinking": null, "options": {},
                    "metadata": self.metadata,
                },
            })),
        })
        .to_string()
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if let Some(plugin) = &self.plugin {
            plugin.read(cx).ask(Ask::Update(self.state(cx)));
        }
        cx.notify();
    }

    fn button(
        &self,
        name: &'static str,
        cx: &Context<Self>,
        press: fn(&mut Self, &mut Context<Self>),
    ) -> impl IntoElement {
        let colors = &cx.theme().colors;
        div()
            .id(name)
            .p_2()
            .border_1()
            .border_color(colors.border)
            .cursor_pointer()
            .child(name)
            .on_click(cx.listener(move |this, _, window, cx| {
                // Without a plugin in between, to compare with.
                let clicked = std::time::Instant::now();
                press(this, cx);
                cx.notify();
                window.on_next_frame(move |window, _| {
                    window.on_next_frame(move |_, _| {
                        eprintln!(
                            "click in the app to the frame after: {:.2} ms",
                            clicked.elapsed().as_secs_f64() * 1e3
                        );
                    });
                });
            }))
    }
}

impl Host for Desk {
    fn call(&mut self, name: &str, input: &Value, cx: &mut Context<Self>) -> Result<(), String> {
        let text = input["text"].as_str().unwrap_or_default();
        match name {
            "composer.setPrompt" => self.prompt = text.into(),
            "composer.insertText" => self.prompt.push_str(text),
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
        Ok(())
    }
}

impl Render for Desk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = &cx.theme().colors;
        div()
            .size_full()
            .flex()
            .bg(colors.surface0)
            .text_color(colors.foreground)
            .text_size(px(14.))
            .child(
                div()
                    .w(px(280.))
                    .p_4()
                    .gap_3()
                    .flex()
                    .flex_col()
                    .border_r_1()
                    .border_color(colors.border)
                    .child("Drawn by the app")
                    .child(self.button("Focus or leave the agent", cx, |this, cx| {
                        this.focused = !this.focused;
                        this.changed(cx);
                    }))
                    .child(self.button("Mark for review", cx, |this, cx| {
                        if let Some(plugin) = &this.plugin {
                            plugin.read(cx).ask(Ask::Select("mark-for-review".into()));
                        }
                    }))
                    .child("Prompt:")
                    .child(self.prompt.clone()),
            )
            .child(div().flex_1().h_full().children(self.surface.clone()))
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let file = arguments.next().expect("a plugin's bundle");
    let bundle = std::fs::read_to_string(&file).expect("a bundle that can be read");
    let shown = arguments
        .next()
        .unwrap_or_else(|| "addWorkspacePanel:composer-tools".into());
    let (kind, id) = shown.split_once(':').expect("<kind>:<id>");
    let (kind, id) = (kind.to_owned(), id.to_owned());

    gpui_platform::application().run(move |cx| {
        theme::init(Preference::Always(ThemeName::Dark), cx);
        let bounds = Bounds::centered(None, size(px(900.), px(600.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        cx.open_window(options, |_, cx| {
            let desk = cx.new(|_| Desk {
                plugin: None,
                surface: None,
                focused: false,
                prompt: String::new(),
                metadata: Map::new(),
            });
            let (state, host) = (desk.read(cx).state(cx), desk.downgrade());
            let plugin = cx.new(|cx| Plugin::start("plugin", bundle, state, host, cx));
            plugin.read(cx).ask(Ask::Mount {
                surface: "main".into(),
                kind,
                id,
            });
            let surface = cx.new(|cx| Surface::new(plugin.clone(), "main", cx));
            desk.update(cx, |desk, _| {
                desk.plugin = Some(plugin);
                desk.surface = Some(surface);
            });
            desk
        })
        .detach_and_log_err(cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}
