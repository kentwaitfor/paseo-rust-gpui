//! The button in the header with the scripts of the open workspace, and its menu.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, EventEmitter, MouseButton, Pixels, Role, SharedString, Stateful,
    Subscription, WeakEntity, Window, div, px,
};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::menu::tag_of;
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::popover::{Opens, Popover, PopoverEvent};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_workspaces::{Link, Script, Stage, Tone};

use crate::names;

/// In every theme.
const BLUE: Color = Color::hex(0x3b_82_f6);
const GREEN: Color = Color::hex(0x22_c5_5e);
pub(crate) const RED: Color = Color::hex(0xef_44_44);

const LEAST: Pixels = px(220.);
const MOST: Pixels = px(300.);
/// How long the mouse rests on a button in the menu before its tooltip comes.
const DELAY: Duration = Duration::from_millis(250);

/// The scripts of the open workspace, and what the daemon is asked already.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scripts {
    pub all: Vec<Script>,
    pub is_starting: bool,
    pub is_stopping: bool,
}

/// What the user wants. Scripts go by their names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptsEvent {
    Start(String),
    Stop(String),
    Restart(String),
    /// The terminal with this ID.
    View(String),
    Open(Link),
    Copy(Link),
}

impl ScriptsEvent {
    const fn closes_menu(&self) -> bool {
        matches!(self, Self::Open(_) | Self::Copy(_))
    }
}

pub struct ScriptsView {
    scripts: Scripts,
    menu: Entity<Popover>,
    _menu: Subscription,
}

impl EventEmitter<ScriptsEvent> for ScriptsView {}

impl ScriptsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let own = cx.weak_entity();
        let make = move |_: &mut Window, cx: &mut Context<Rows>| Rows::new(own.clone(), cx);
        let menu = cx.new(|cx| {
            let widths = (LEAST, MOST);
            Popover::like_menu(names::SCRIPTS_MENU, Opens::BelowAtEnd, widths, make, cx)
        });
        Self {
            _menu: cx.subscribe(&menu, |_, _, _: &PopoverEvent, cx| cx.notify()),
            scripts: Scripts::default(),
            menu,
        }
    }

    pub fn show(&mut self, scripts: Scripts, cx: &mut Context<Self>) {
        if self.scripts != scripts {
            self.scripts = scripts;
            cx.notify();
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.scripts.all.is_empty()
    }

    pub(crate) fn all(&self) -> &Scripts {
        &self.scripts
    }

    /// The user chose this somewhere else.
    pub(crate) fn want_from_menu(event: ScriptsEvent, cx: &mut Context<Self>) {
        cx.emit(event);
    }

    fn want(&self, event: ScriptsEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.closes_menu() {
            self.menu.update(cx, |menu, cx| menu.close(window, cx));
        }
        cx.emit(event);
    }
}

impl Render for ScriptsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let is_running = self.scripts.all.iter().any(Script::is_running);
        let tone = if is_running {
            Tone::Running
        } else {
            Tone::Idle
        };
        let filled = theme.colors.surface2;
        let is_open = self.menu.read(cx).is_open();
        let height = if Pointer::of(cx).is_finger() {
            px(32.)
        } else {
            px(26.)
        };
        let button = div()
            .named(names::SCRIPTS_BUTTON)
            .role(Role::Button)
            .aria_label("Workspace scripts")
            .aria_expanded(is_open)
            .h(height)
            .px_2()
            .flex()
            .items_center()
            .gap_1()
            .rounded(radius::MD)
            .border_1()
            .border_color(theme.colors.border_accent)
            .when(is_open, |button| button.bg(filled))
            .hover(move |button| button.bg(filled))
            // Otherwise pressing it would also move the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(draw(Icon::Play, icon::SM, color(tone, theme)))
            .child(draw(
                Icon::ChevronDown,
                icon::MD,
                theme.colors.foreground_extra_muted,
            ));
        let menu = self.menu.clone();
        let button = Control::new(names::SCRIPTS_BUTTON, button, Ring::Missing).on_click(Box::new(
            move |_, window, cx| menu.update(cx, |menu, cx| menu.toggle(window, cx)),
        ));
        div()
            .relative()
            .flex_none()
            .child(button)
            .child(self.menu.clone())
    }
}

fn draw(icon: Icon, size: Pixels, color: Color) -> gpui::Svg {
    icon.draw(size, Sizing::Pointer).text_color(color)
}

pub(crate) fn color(tone: Tone, theme: &Theme) -> Color {
    match tone {
        Tone::Idle => theme.colors.foreground_muted,
        Tone::Running => BLUE,
        Tone::Healthy => GREEN,
        Tone::Unhealthy => RED,
    }
}

/// What is in the menu while it is open.
struct Rows {
    own: WeakEntity<ScriptsView>,
}

/// A small button at the end of a row.
struct RowButton {
    /// Its part of the name.
    name: &'static str,
    label: String,
    tooltip: &'static str,
    icon: (Icon, Pixels),
    is_disabled: bool,
    event: ScriptsEvent,
}

impl Rows {
    fn new(own: WeakEntity<ScriptsView>, cx: &mut Context<Self>) -> Self {
        if let Some(own) = own.upgrade() {
            cx.observe(&own, |_, _, cx| cx.notify()).detach();
        }
        Self { own }
    }

    fn button(&self, script: &Script, button: RowButton, theme: &Theme) -> Control {
        let name = names::script_button(button.name, &script.name);
        let foreground = theme.colors.foreground;
        let (drawing, size) = button.icon;
        let drawing = draw(drawing, size, theme.colors.foreground_muted);
        let group = SharedString::from(name.as_str().to_owned());
        let drawing = if button.is_disabled {
            drawing
        } else {
            drawing.group_hover(group.clone(), move |icon| icon.text_color(foreground))
        };
        let drawn = div()
            .group(group)
            .named(name.clone())
            .role(Role::Button)
            .aria_label(button.label)
            .flex_none()
            .p(px(2.))
            .child(drawing);
        let (own, event) = (self.own.clone(), button.event);
        // Either one takes the place of the other.
        let place = match button.name {
            "start" | "stop" => "start-or-stop",
            other => other,
        };
        Control::new(name, drawn, Ring::Around(px(0.)))
            .in_place(names::script_button(place, &script.name))
            .inert(button.is_disabled)
            .tooltip(Tooltip {
                delay: DELAY,
                ..Tooltip::new(button.tooltip, Side::Top)
            })
            .on_click(Box::new(move |_, window, cx| {
                // The menu is gone with its view.
                let _ = own.update(cx, |own, cx| own.want(event.clone(), window, cx));
            }))
    }

    fn buttons(script: &Script, scripts: &Scripts) -> Vec<RowButton> {
        let name = &script.name;
        let Stage::Running { terminal, link, .. } = &script.stage else {
            return vec![RowButton {
                name: "start",
                label: format!("Run {name} script"),
                tooltip: "Run",
                icon: (Icon::Play, px(11.)),
                is_disabled: scripts.is_starting,
                event: ScriptsEvent::Start(name.clone()),
            }];
        };
        let open = link.as_ref().map(|link| RowButton {
            name: "open",
            label: format!("View {name} service"),
            tooltip: "View service",
            icon: (Icon::Eye, px(12.)),
            is_disabled: false,
            event: ScriptsEvent::Open(link.clone()),
        });
        let view = terminal.as_ref().map(|terminal| RowButton {
            name: "view",
            label: format!("View {name} terminal"),
            tooltip: "View terminal",
            icon: (Icon::SquareTerminal, px(12.)),
            is_disabled: false,
            event: ScriptsEvent::View(terminal.clone()),
        });
        let restart = RowButton {
            name: "restart",
            label: format!("Restart {name}"),
            tooltip: "Restart",
            icon: (Icon::RotateCw, px(11.)),
            is_disabled: scripts.is_stopping,
            event: ScriptsEvent::Restart(name.clone()),
        };
        let stop = RowButton {
            name: "stop",
            label: format!("Stop {name}"),
            tooltip: "Stop",
            icon: (Icon::Square, px(11.)),
            is_disabled: scripts.is_stopping,
            event: ScriptsEvent::Stop(name.clone()),
        };
        let all = open.into_iter().chain(view).chain([restart, stop]);
        all.collect()
    }

    fn row(&self, script: &Script, scripts: &Scripts, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let is_running = script.is_running();
        let kind = if script.is_service {
            Icon::Globe
        } else {
            Icon::SquareTerminal
        };
        let name = div()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(px(18.))
            .text_color(if is_running {
                colors.foreground
            } else {
                colors.foreground_muted
            })
            .child(script.name.clone());
        let exit_code = match script.stage {
            Stage::Stopped { exit_code } => exit_code,
            Stage::Running { .. } => None,
        };
        let height = if Pointer::of(cx).is_finger() {
            px(44.)
        } else {
            px(28.)
        };
        let first = div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .min_h(height)
            .child(draw(kind, icon::SM, color(script.tone(), theme)))
            .child(name)
            .children(exit_code.map(|code| {
                let (text, color) = ending(code, theme);
                tag_of(text, color, theme)
            }))
            .child(div().flex_1().min_w_0());
        let buttons = Self::buttons(script, scripts).into_iter();
        let first = first.children(buttons.map(|button| self.button(script, button, theme)));
        let link = match &script.stage {
            Stage::Running { link, .. } => link.as_ref(),
            Stage::Stopped { .. } => None,
        };
        div()
            .named(names::script(&script.name))
            .aria_label(format!("{} script", script.name))
            .child(first)
            .children(link.map(|link| self.link(script, link, theme)))
    }

    fn link(&self, script: &Script, link: &Link, theme: &Theme) -> Div {
        let copy = RowButton {
            name: "copy",
            label: format!("Copy {} URL", script.name),
            tooltip: "Copy URL",
            icon: (Icon::Copy, px(11.)),
            is_disabled: false,
            event: ScriptsEvent::Copy(link.clone()),
        };
        let label = div()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.sm)
            .line_height(px(14.))
            .text_color(theme.colors.foreground_muted)
            .child(link.label.clone());
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            // Below the icon of the script.
            .child(div().size(icon::SM).flex_none())
            .child(label);
        div()
            .mt(px(2.))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(2.))
            .min_h(px(18.))
            .child(text)
            .child(self.button(script, copy, theme))
    }
}

/// How it ended, and the color of that.
pub(crate) fn ending(code: i64, theme: &Theme) -> (String, Color) {
    let color = match code {
        0 => theme.colors.foreground_muted,
        _ => theme.colors.signals.status_danger,
    };
    (format!("exit {code}"), color)
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = div().flex().flex_col();
        let Some(own) = self.own.upgrade() else {
            return rows;
        };
        let scripts = &own.read(cx).scripts;
        rows.children(
            scripts
                .all
                .iter()
                .map(|script| self.row(script, scripts, cx)),
        )
    }
}
