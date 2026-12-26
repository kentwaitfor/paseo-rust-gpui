//! Asks which daemon something is for, over the whole window.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, Context, Div, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, KeyDownEvent, Pixels, Role, ScrollHandle, SharedString, Stateful, Subscription,
    Window, div, px, relative,
};
use paseo_ui::curve::ease_out_cubic;
use paseo_ui::font::lines;
use paseo_ui::form;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::overlay::{Overlay, focus_beside};
use paseo_ui::pointer::sizing;
use paseo_ui::shell::{FocusNext, FocusPrevious};
use paseo_ui::system_view::{covers, shades};
use paseo_ui::text_field::{Help, Kind, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::HostId;

use crate::names;
use crate::new_workspace::Daemon;
use crate::new_workspace::hosts::{Link, connection_line, offline};

const WIDTH: Pixels = px(640.);
/// Of all rows together. More of them scroll.
const MOST: Pixels = px(420.);
const LEAST_ROW: Pixels = px(56.);
/// Of the first line of a row, and what is beside it.
const LINE: Pixels = px(20.);
const FADE: Duration = Duration::from_millis(250);
/// How dark the rest of the window gets.
const SHADE: f32 = 0.5;

/// The user chose this one, and it is closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostChosen(pub HostId);

/// It draws nothing until it opens.
pub struct HostChooser {
    open: Option<Open>,
    field: Entity<TextField>,
    focus: FocusHandle,
    focus_before: Option<FocusHandle>,
    rows: ScrollHandle,
    /// How often it was open.
    count: usize,
    _field: Subscription,
}

struct Open {
    title: SharedString,
    hosts: Vec<Daemon>,
    /// Of those that fit what is typed, the one that Enter takes.
    active: usize,
    _overlay: Overlay,
}

#[derive(Clone, Copy)]
enum Key {
    Up,
    Down,
    Enter,
    Escape,
}

impl Key {
    fn of(key: &str) -> Option<Self> {
        Some(match key {
            "up" => Self::Up,
            "down" => Self::Down,
            "enter" => Self::Enter,
            "escape" => Self::Escape,
            _ => return None,
        })
    }
}

fn fits(host: &Daemon, typed: &str) -> bool {
    let typed = typed.trim().to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&typed);
    has(&host.label) || has(&host.id)
}

impl EventEmitter<HostChosen> for HostChooser {}

impl HostChooser {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let own = cx.weak_entity();
        let field = cx.new(|cx| {
            let label = "Search hosts...";
            let mut field = TextField::new(names::HOST_SEARCH, label, Kind::Line, window, cx)
                .clear_placeholder()
                .help(Help {
                    knows_words: false,
                    ..Help::default()
                })
                .on_key(move |key, window, cx| {
                    let Some(key) = Key::of(&key.key) else {
                        return false;
                    };
                    // The field is in the chooser, so that is there.
                    own.update(cx, |own, cx| own.press(key, window, cx))
                        .unwrap_or(false)
                });
            field.set_placeholder(label, cx);
            field
        });
        Self {
            _field: cx.subscribe_in(&field, window, |own, _, event, window, cx| match event {
                TextFieldEvent::Changed => own.typed(cx),
                // The Return key of a phone comes without a key.
                TextFieldEvent::Return => {
                    own.press(Key::Enter, window, cx);
                }
                _ => {}
            }),
            open: None,
            field,
            focus: cx.focus_handle(),
            focus_before: None,
            rows: ScrollHandle::new(),
            count: 0,
        }
    }

    pub fn open(
        &mut self,
        title: impl Into<SharedString>,
        hosts: Vec<Daemon>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.open.is_none() {
            self.focus_before = window.focused(cx);
        }
        self.open = Some(Open {
            title: title.into(),
            hosts,
            active: 0,
            _overlay: Overlay::new(cx),
        });
        self.count += 1;
        self.rows.scroll_to_item(0);
        self.clear(window, cx);
    }

    pub const fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Takes over what is known of the daemons now. One that is new is not among those to choose from.
    pub fn follow(&mut self, hosts: &[Daemon], cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        let now = |own: &Daemon| hosts.iter().find(|host| host.id == own.id).cloned();
        let now: Vec<_> = open.hosts.iter().filter_map(now).collect();
        if open.hosts != now {
            open.hosts = now;
            cx.notify();
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        if let Some(before) = self.focus_before.take()
            && self.focus.contains_focused(window, cx)
        {
            window.focus(&before, cx);
        }
        cx.notify();
    }

    fn choose(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        cx.emit(HostChosen(HostId(id.to_owned())));
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| {
            field.set_text("", window, cx);
            field.focus(window, cx);
        });
        self.typed(cx);
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open {
            open.active = 0;
            cx.notify();
        }
    }

    /// Those that fit what is typed, and which of them is the active one.
    fn found<'a>(&self, open: &'a Open, cx: &App) -> (Vec<&'a Daemon>, usize) {
        let typed = self.field.read(cx).text();
        let found = open.hosts.iter().filter(|host| fits(host, typed));
        let found: Vec<_> = found.collect();
        let active = open.active.min(found.len().saturating_sub(1));
        (found, active)
    }

    /// False if the key is for something else.
    fn press(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(open) = &self.open else { return false };
        let (found, active) = self.found(open, cx);
        let count = found.len();
        let to = match key {
            Key::Escape => {
                self.close(window, cx);
                return true;
            }
            Key::Enter => {
                let chosen = found.get(active).map(|host| host.id.clone());
                let is_chosen = chosen.is_some();
                if let Some(id) = chosen {
                    self.choose(&id, window, cx);
                }
                return is_chosen;
            }
            _ if count == 0 => return false,
            Key::Down => (active + 1) % count,
            Key::Up => (active + count - 1) % count,
        };
        if let Some(open) = &mut self.open {
            open.active = to;
        }
        self.rows.scroll_to_item(to);
        cx.notify();
        true
    }

    /// Keys that the field did not hear because it does not have the focus.
    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.field.focus_handle(cx).is_focused(window) {
            return;
        }
        let key = Key::of(&event.keystroke.key);
        if key.is_some_and(|key| self.press(key, window, cx)) {
            cx.stop_propagation();
        }
    }

    fn draw_header(&self, open: &Open, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let search = form::filter(
            (names::HOST_SEARCH_FRAME, names::HOST_SEARCH_CLEAR),
            &self.field,
            Box::new(cx.listener(|own, _, window, cx| own.clear(window, cx))),
            sizing(window, cx),
            window,
            cx,
        );
        let title = div()
            .text_size(theme.font_sizes.base)
            .line_height(lines(window).0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.colors.foreground)
            .child(open.title.clone());
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .border_b_1()
            .border_color(theme.colors.border)
            .child(title)
            .child(search)
    }

    fn draw_row(host: &Daemon, is_active: bool, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let highlight = theme.colors.surface_selected;
        let dot = div()
            .flex_none()
            .w(icon::MD)
            .h(LINE)
            .flex()
            .items_center()
            .justify_center()
            .child(host.link.dot(theme));
        let machine = host.icon.draw(icon::SM, Sizing::Pointer).flex_none();
        let name = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(LINE)
            .text_color(theme.colors.foreground)
            .child(host.label.clone());
        let title = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(machine.text_color(theme.colors.foreground_muted))
            .child(name);
        let way = host.way.as_ref().map(|way| connection_line(way, theme));
        let end = (host.link == Link::Offline).then(|| offline(theme));
        let id = host.id.clone();
        div()
            .named(names::host_row(&host.id))
            .role(Role::ListBoxOption)
            .aria_label(host.label.clone())
            .aria_selected(is_active)
            .min_h(LEAST_ROW)
            .flex()
            .items_start()
            .gap_3()
            .px_4()
            .py_3()
            .cursor_pointer()
            .when(is_active, |row| row.bg(highlight))
            .hover(move |row| row.bg(highlight))
            .active(move |row| row.bg(highlight))
            .on_click(cx.listener(move |own, _, window, cx| own.choose(&id, window, cx)))
            .child(dot)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(title)
                    .children(way),
            )
            .child(
                div()
                    .flex_none()
                    .h(LINE)
                    .flex()
                    .items_center()
                    .children(end),
            )
    }

    fn draw_rows(&self, open: &Open, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let (found, active) = self.found(open, cx);
        let nothing = found.is_empty().then(|| {
            div()
                .px_4()
                .py_3()
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.foreground_muted)
                .child("No matching hosts")
        });
        let rows = found.iter().enumerate();
        let rows = rows.map(|(at, host)| Self::draw_row(host, at == active, cx));
        div()
            .named(names::HOST_CHOICES)
            .role(Role::ListBox)
            .aria_label(open.title.clone())
            .min_h_0()
            .max_h(MOST)
            .py_2()
            .overflow_y_scroll()
            .track_scroll(&self.rows)
            .children(nothing)
            .children(rows)
    }

    fn draw_panel(&self, open: &Open, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        div()
            .named(names::HOST_PANEL)
            .role(Role::Dialog)
            .aria_label(open.title.clone())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::hear_key))
            .on_action(cx.listener(|own, _: &FocusNext, window, cx| {
                focus_beside(&own.focus, false, window, cx);
            }))
            .on_action(cx.listener(|own, _: &FocusPrevious, window, cx| {
                focus_beside(&own.focus, true, window, cx);
            }))
            .occlude()
            .w(WIDTH)
            .max_w(relative(0.92))
            .max_h(relative(0.8))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface0)
            .shadow(vec![theme.shadows.lg.cast()])
            .child(covers(radius::LG))
            .child(self.draw_header(open, window, cx))
            .child(self.draw_rows(open, window, cx))
    }
}

impl Render for HostChooser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(open) = &self.open else {
            return div().into_any_element();
        };
        let backdrop = div()
            .named(names::HOST_BACKDROP)
            .absolute()
            .size_full()
            .bg(gpui::black().opacity(SHADE))
            .child(shades(SHADE))
            .on_click(cx.listener(|own, _, window, cx| own.close(window, cx)));
        let fade = Animation::new(FADE).with_easing(ease_out_cubic);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .child(backdrop)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt_12()
                    .child(self.draw_panel(open, window, cx)),
            )
            .with_animation(("host-chooser", self.count), fade, |all, part| {
                all.opacity(part)
            })
            .into_any_element()
    }
}
