//! The list over the window with which one switches between the workspaces that were open last.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, EventEmitter, FocusHandle, FontFeatures, FontWeight, KeyDownEvent, Pixels,
    Role, SharedString, Stateful, Task, Window, div, px,
};
use jiff::Zoned;
use paseo_client::chat::Time;
use paseo_shortcuts::{Digit, Press};
use paseo_ui::color::Color;
use paseo_ui::font::lines;
use paseo_ui::host_badge::HostBadge;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::overlay::Overlay;
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::{FocusNext, FocusPrevious};
use paseo_ui::shortcuts::pressed;
use paseo_ui::system_view::{covers, shades};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_ui::tight::tight;
use paseo_workspaces::switcher::{Candidate, DELAY, Direction, Stays, Switcher};
use paseo_workspaces::{ChangeRequest, Dock, WorkspaceKey};

use crate::ago::{ago, until};
use crate::hosts::{Badges, Hosts, badges};
use crate::mark::{self, Backdrop};
use crate::meta::change_icon;
use crate::names;
use crate::sizes::{LINE, TITLE_LINE};

const TITLE: &str = "Recent workspaces";
const WIDTH: Pixels = px(520.);
const PICTURE: Pixels = px(22.);
const KEY: Pixels = px(20.);
const KEY_LINE: Pixels = px(14.);
/// How dark the rest of the window gets.
const SHADE: f32 = 0.36;

/// What the user wants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentEvent {
    /// It can be gone by now.
    Open(WorkspaceKey),
}

/// The keys that keep it open, as they are written on this keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The one that opens a workspace when it comes up.
    pub modifier: SharedString,
    /// What is pressed with it to go on. `None` if the user took it away.
    pub cycle: Option<SharedString>,
}

/// It covers the window while it is shown, and draws nothing else before.
///
/// Whoever has it tells it about the keys that were set for it. It hears those that always do the
/// same, such as the arrows, by itself.
pub struct RecentView {
    switcher: Switcher,
    held: Option<Held>,
    focus: FocusHandle,
    focus_before: Option<FocusHandle>,
    /// While it is shown.
    overlay: Option<Overlay>,
    wait: Option<Task<()>>,
    /// Draws it again when a time in it changes, and when that is.
    tick: Option<(Time, Task<()>)>,
    clock: Rc<dyn Fn(&App) -> Zoned>,
    /// Of the daemons, if there are several.
    badges: Badges,
}

impl EventEmitter<RecentEvent> for RecentView {}

impl RecentView {
    /// `clock` tells the time where the user is.
    pub fn new(clock: impl Fn(&App) -> Zoned + 'static, cx: &Context<Self>) -> Self {
        Self {
            switcher: Switcher::default(),
            held: None,
            focus: cx.focus_handle(),
            focus_before: None,
            overlay: None,
            wait: None,
            tick: None,
            clock: Rc::new(clock),
            badges: Badges::default(),
        }
    }

    /// Also before it is shown.
    pub const fn is_open(&self) -> bool {
        self.switcher.open().is_some()
    }

    pub fn is_shown(&self) -> bool {
        self.switcher.open().is_some_and(|open| open.is_shown)
    }

    /// Its keys were pressed. Without `held`, it stays until something is chosen. False if there is
    /// nothing to switch to.
    pub fn cycle(
        &mut self,
        direction: Direction,
        held: Option<Held>,
        current: Option<&WorkspaceKey>,
        candidates: impl FnOnce() -> Vec<Candidate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let was_open = self.is_open();
        let stays = match held {
            Some(_) => Stays::WhileHeld,
            None => Stays::UntilChosen,
        };
        if !self.switcher.cycle(direction, stays, current, candidates) {
            return false;
        }
        if !was_open {
            self.held = held;
        }
        self.follow(window, cx);
        true
    }

    pub fn show_hosts(&mut self, hosts: &Hosts, cx: &mut Context<Self>) {
        let badges = match hosts.len() {
            0 | 1 => Badges::default(),
            _ => badges(hosts),
        };
        if self.badges != badges {
            self.badges = badges;
            cx.notify();
        }
    }

    pub fn show_until_chosen(
        &mut self,
        current: Option<&WorkspaceKey>,
        candidates: Vec<Candidate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.held = None;
        self.switcher.show_until_chosen(current, candidates);
        self.follow(window, cx);
    }

    /// The key that is held came up.
    pub fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.switcher.let_go();
        self.finish(chosen, window, cx);
    }

    /// Nothing is chosen, such as when the user goes to another program.
    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher.cancel();
        self.follow(window, cx);
    }

    fn step(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher.step(direction);
        self.follow(window, cx);
    }

    fn finish(
        &mut self,
        chosen: Option<WorkspaceKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = chosen else { return };
        // The keyboard is for what opens now.
        self.focus_before = None;
        self.follow(window, cx);
        cx.emit(RecentEvent::Open(key));
    }

    /// Brings the rest in line with whether it is open and shown.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        match self.switcher.open().map(|open| open.is_shown) {
            None => {
                self.wait = None;
                self.tick = None;
                let before = self.focus_before.take();
                if self.overlay.take().is_some()
                    && self.focus.contains_focused(window, cx)
                    && let Some(before) = before
                {
                    window.focus(&before, cx);
                }
            }
            Some(false) => {
                let timer = cx.background_executor().timer(DELAY);
                self.wait = Some(cx.spawn_in(window, async move |view, cx| {
                    timer.await;
                    // If one of them is gone, there is nothing to show.
                    let _ = view.update_in(cx, |view, window, cx| {
                        view.switcher.show();
                        view.follow(window, cx);
                    });
                }));
            }
            Some(true) => {
                self.wait = None;
                if self.overlay.is_none() {
                    self.overlay = Some(Overlay::new(cx));
                    self.focus_before = window.focused(cx);
                    window.focus(&self.focus, cx);
                }
            }
        }
    }

    fn hear_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = pressed(&event.keystroke, window.modifiers());
        if press.is_some_and(|press| self.press(&press, window, cx)) {
            cx.stop_propagation();
        }
    }

    /// The keys that always do the same. False if this is none of them.
    pub fn press(&mut self, press: &Press, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let is_shown = self.is_shown();
        // Before it is shown, only this one is for it.
        if !is_shown && !(self.is_open() && press.key == "Escape") {
            return false;
        }
        match &*press.key {
            "Escape" => self.cancel(window, cx),
            "Enter" => {
                // Without any workspace, it only closes.
                match self.switcher.choose_selected() {
                    None => self.follow(window, cx),
                    chosen => self.finish(chosen, window, cx),
                }
            }
            "ArrowDown" => self.step(Direction::Next, window, cx),
            "ArrowUp" => self.step(Direction::Previous, window, cx),
            // With a modifier that is held. Without one, it is an action.
            "Tab" if press.shift => {
                self.step(Direction::Previous, window, cx);
            }
            "Tab" => self.step(Direction::Next, window, cx),
            _ => {
                let number = press.digit().map(Digit::get);
                let Some(number) = number.filter(|number| *number <= 5) else {
                    return false;
                };
                let chosen = self.switcher.choose(number - 1);
                self.finish(chosen, window, cx);
            }
        }
        true
    }

    fn follow_time(&mut self, now: &Zoned, cx: &Context<Self>) {
        let open = self.switcher.open();
        let used = open
            .into_iter()
            .flat_map(|open| &open.candidates)
            .filter_map(|own| own.used);
        let first = used
            .filter_map(|used| ago(used, now).1)
            .min_by_key(|time| time.0);
        if self.tick.as_ref().map(|(due, _)| *due) == first {
            return;
        }
        self.tick = first.map(|due| {
            let timer = cx.background_executor().timer(until(due, now));
            let task = cx.spawn(async move |view, cx| {
                timer.await;
                let _ = view.update(cx, |view: &mut Self, cx| {
                    view.tick = None;
                    cx.notify();
                });
            });
            (due, task)
        });
    }

    fn draw_row(
        &self,
        place: usize,
        own: &Candidate,
        is_selected: bool,
        look: &Look,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let name = names::recent_row(&own.workspace.key);
        let group = SharedString::from(name.as_str().to_owned());
        let backdrop = Backdrop::of_tab(group.clone(), Dock::Main, is_selected, false);
        let (hovered, pressed) = (colors.surface_hover, colors.surface_selected);
        let title = div()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(TITLE_LINE)
            .text_color(colors.foreground)
            .child(own.title.clone());
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(title)
            .child(meta(own, self.badges.get(&own.workspace.key.host), theme));
        let time = own.used.map(|used| ago(used, &look.now).0);
        let heard = heard(own, time.as_deref());
        let time = time.map(|time| {
            tabular(div())
                .text_size(theme.font_sizes.sm)
                .line_height(LINE)
                .text_color(colors.foreground_muted)
                .child(tight(time))
        });
        let number = look
            .shows_keys
            .then(|| keycap(place + 1, is_selected, theme));
        let choose = cx.listener(move |view, _, window, cx| {
            let chosen = view.switcher.choose(place);
            view.finish(chosen, window, cx);
        });
        div()
            .group(group)
            .named(name)
            .role(Role::MenuItem)
            .aria_label(heard)
            .aria_selected(is_selected)
            .min_h(px(52.))
            .flex()
            .items_center()
            .gap_3()
            .p_2()
            .rounded(radius::LG)
            .map(|row| match is_selected {
                true => row.bg(pressed),
                false => row
                    .hover(move |row| row.bg(hovered))
                    .active(move |row| row.bg(pressed)),
            })
            .on_click(choose)
            .child(picture(own, &backdrop, theme))
            .child(words)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .children(time)
                    .children(number),
            )
    }

    fn draw_footer(&self, count: usize, theme: &Theme) -> Stateful<Div> {
        let held = self.held.as_ref();
        let cycle = held.and_then(|held| held.cycle.clone());
        let switch = held.map_or("⏎".into(), |held| {
            SharedString::from(format!("Release {}", held.modifier))
        });
        let group = || div().flex().items_center().gap_3();
        div()
            .named(names::RECENT_FOOTER)
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_2()
            .border_t_1()
            // GPUI cuts at straight edges only.
            .rounded_b(radius::XL - px(1.))
            .border_color(theme.colors.border)
            .bg(theme.colors.surface1)
            .child(
                group()
                    .child(hint(cycle.unwrap_or("Tab".into()), "cycle", theme))
                    .when(count > 1, |group| {
                        group.child(hint(format!("1–{count}").into(), "jump", theme))
                    }),
            )
            .child(group().child(hint(switch, "switch", theme)).child(hint(
                "Esc".into(),
                "cancel",
                theme,
            )))
    }

    fn draw_card(&self, look: &Look, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let open = self.switcher.open();
        let all = open.map_or(&[][..], |open| &open.candidates);
        let selected = open.map(|open| open.selected);
        let header = div()
            .px_4()
            .pt_3()
            .pb_2()
            .text_size(theme.font_sizes.sm)
            .line_height(LINE)
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.foreground_muted)
            .child(TITLE);
        let rows = all.iter().enumerate();
        let rows =
            rows.map(|(place, own)| self.draw_row(place, own, Some(place) == selected, look, cx));
        let content = match all {
            [] => div()
                .px_4()
                .py_6()
                .text_center()
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(colors.foreground_muted)
                .child("No recent workspaces")
                .into_any_element(),
            _ => div()
                .named(names::RECENT_LIST)
                .px_2()
                .pb_2()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(rows)
                .into_any_element(),
        };
        let has_footer = look.shows_keys && !all.is_empty();
        div()
            .named(names::RECENT)
            .role(Role::Menu)
            .aria_label(TITLE)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::hear_key))
            .on_action(cx.listener(|view, _: &FocusNext, window, cx| {
                view.step(Direction::Next, window, cx);
            }))
            .on_action(cx.listener(|view, _: &FocusPrevious, window, cx| {
                view.step(Direction::Previous, window, cx);
            }))
            .occlude()
            .w(WIDTH)
            .max_w_full()
            .flex_none()
            .overflow_hidden()
            .rounded(radius::XL)
            .border_1()
            .border_color(colors.border_accent)
            .bg(colors.surface0)
            .shadow(vec![theme.shadows.lg.cast()])
            .child(covers(radius::XL))
            .child(header)
            .child(content)
            .children(has_footer.then(|| self.draw_footer(all.len(), theme)))
    }
}

/// What is the same for all of it while it is drawn.
struct Look {
    now: Zoned,
    /// Not without a keyboard.
    shows_keys: bool,
}

impl Render for RecentView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.overlay.is_none() {
            return div().into_any_element();
        }
        let look = Look {
            now: (self.clock)(cx),
            shows_keys: !Pointer::of(cx).is_finger(),
        };
        self.follow_time(&look.now, cx);
        let backdrop = div()
            .named(names::RECENT_BACKDROP)
            .role(Role::Button)
            .aria_label("Close")
            .absolute()
            .size_full()
            .bg(gpui::black().opacity(SHADE))
            .child(shades(SHADE))
            .on_click(cx.listener(|view, _, window, cx| view.cancel(window, cx)));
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
                    .justify_center()
                    .px_4()
                    .pb_16()
                    .child(self.draw_card(&look, window, cx)),
            )
            .into_any_element()
    }
}

/// Its digits are all equally wide.
fn tabular(mut text: Div) -> Div {
    let features = FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]));
    text.text_style().font_features = Some(features);
    text
}

/// Of its project, with how it is in the corner.
fn picture(own: &Candidate, backdrop: &Backdrop, theme: &Theme) -> Div {
    let picture = match (&own.workspace.project, &own.project) {
        (Some(key), Some(name)) => mark::tile(key, name, PICTURE)
            .text_size(px(11.))
            .line_height(px(13.))
            .into_any_element(),
        _ => div()
            .named(names::RECENT_NO_PROJECT)
            .size(PICTURE)
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::NoProject
                    .draw(icon::MD, Sizing::Pointer)
                    .text_color(theme.colors.foreground_muted),
            )
            .into_any_element(),
    };
    let badge = mark::small_badge(own.workspace.state, backdrop, theme);
    div()
        .relative()
        .size(PICTURE)
        .flex_none()
        .child(picture)
        .children(badge)
}

/// All that is written on its row.
fn heard(own: &Candidate, time: Option<&str>) -> String {
    let workspace = &own.workspace;
    let change = workspace.change.as_ref();
    let change = change.map(|change| format!("#{}", change.number));
    let parts = [
        Some(&*own.title),
        own.project.as_deref(),
        workspace.branch.as_deref(),
        change.as_deref(),
        time,
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Its project, branch, pull request and daemon, with a dot between them.
fn meta(own: &Candidate, badge: Option<&HostBadge>, theme: &Theme) -> Div {
    let muted = theme.colors.foreground_muted;
    let item = |drawing: Icon, color: Color| {
        // A long name makes it smaller too, as in the original.
        let drawing = drawing.draw(icon::XS, Sizing::Pointer).text_color(color);
        let drawing = drawing.flex_shrink(1.).min_w_0();
        div().flex().items_center().gap_1().child(drawing)
    };
    let project = own.project.clone();
    let project = project.map(|name| tight(name).into_any_element());
    let branch = own.workspace.branch.clone().map(|branch| {
        item(Icon::GitBranch, muted)
            .min_w_0()
            .flex_shrink(1.)
            .child(tight(branch).shortens())
            .into_any_element()
    });
    let change = own.workspace.change.as_ref().map(|change: &ChangeRequest| {
        let (drawing, color) = change_icon(change.state, theme);
        item(drawing, color)
            .flex_none()
            .child(tight(format!("#{}", change.number)))
            .into_any_element()
    });
    let badge = badge.map(|badge| {
        let badge = badge.clone().draw(theme);
        let name = names::host_badge(&own.workspace.key.host);
        badge.named(name).into_any_element()
    });
    let parts = [project, branch, change, badge].into_iter().flatten();
    let parts = parts.enumerate().flat_map(|(place, part)| {
        let dot = (place > 0).then(|| {
            div()
                .flex_none()
                .text_color(theme.colors.foreground_extra_muted)
                .child(tight("·"))
                .into_any_element()
        });
        dot.into_iter().chain([part])
    });
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(theme.font_sizes.sm)
        .line_height(LINE)
        .text_color(muted)
        .children(parts)
}

fn keycap(number: usize, is_selected: bool, theme: &Theme) -> Stateful<Div> {
    let colors = &theme.colors;
    let (border, background, text) = match is_selected {
        true => (colors.border_focus, colors.surface0, colors.foreground),
        false => (colors.border, colors.surface1, colors.foreground_muted),
    };
    tabular(key(border, background, theme))
        .px_1()
        .text_color(text)
        .child(tight(number.to_string()))
        .named(names::recent_key(number))
}

/// The frame of a key.
fn key(border: Color, background: Color, theme: &Theme) -> Div {
    div()
        .min_w(KEY)
        .h(KEY)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::BASE)
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(theme.font_sizes.sm)
        .line_height(KEY_LINE)
}

/// A key, and what it does.
fn hint(keys: SharedString, what: &'static str, theme: &Theme) -> Div {
    let colors = &theme.colors;
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(theme.font_sizes.sm)
        .line_height(LINE)
        .text_color(colors.foreground_muted)
        .child(
            key(colors.border, colors.surface0, theme)
                .min_w_0()
                .px(px(6.))
                .child(tight(keys)),
        )
        .child(tight(what))
}
