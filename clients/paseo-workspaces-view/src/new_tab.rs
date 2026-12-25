//! What a new tab shows: a list of what it can become.
//!
//! The original also offers changes, files, a browser and the last archived agents, and leads to the
//! settings of the profiles.

use gpui::prelude::*;
use gpui::{
    App, Context, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Pixels, Role, SharedString,
    Window, container_query, div, px,
};
use paseo_ui::font::{line_height, lines};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::shortcut::{Keyboard, Shortcut};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::names;
use crate::tabs::{NEW_TERMINAL, NewTab, NewTabs};

const WIDEST: Pixels = px(380.);
const PADDING: Pixels = px(24.);
const ROW: Pixels = px(44.);
const BETWEEN_ROWS: Pixels = px(4.);
const BETWEEN_GROUPS: Pixels = px(32.);
const LABEL: Pixels = px(20.);
/// Of the space above the list, which is at most half of what the list leaves.
const MOST_ABOVE: Pixels = px(64.);

/// The page of a new tab.
pub struct NewTabView {
    offer: NewTabs,
    page: FocusHandle,
    /// One for each row.
    rows: Vec<FocusHandle>,
}

impl EventEmitter<NewTab> for NewTabView {}

struct Row {
    name: Name,
    label: SharedString,
    icon: Icon,
    shortcut: Option<Shortcut>,
    becomes: NewTab,
}

struct Group {
    label: Option<&'static str>,
    rows: Vec<Row>,
}

impl Group {
    fn height(&self) -> Pixels {
        let gaps = self.rows.len() - usize::from(self.label.is_none());
        let label = self.label.map_or(px(0.), |_| LABEL);
        label + ROW * self.rows.len() + BETWEEN_ROWS * gaps
    }
}

impl NewTabView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            offer: NewTabs::default(),
            page: cx.focus_handle(),
            rows: Vec::new(),
        };
        view.make_rows(cx);
        view
    }

    pub fn offer(&mut self, offer: &NewTabs, cx: &mut Context<Self>) {
        if self.offer != *offer {
            self.offer = offer.clone();
            self.make_rows(cx);
            cx.notify();
        }
    }

    fn make_rows(&mut self, cx: &Context<Self>) {
        let count = self.groups().iter().map(|group| group.rows.len()).sum();
        self.rows.resize_with(count, || cx.focus_handle());
    }

    /// Gives the first row the focus, unless one has it already.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if !self.page.contains_focused(window, cx) {
            self.focus_first(window, cx);
        }
    }

    fn focus_first(&self, window: &mut Window, cx: &mut App) {
        if let Some(first) = self.rows.first() {
            first.focus(window, cx);
        }
    }

    fn groups(&self) -> Vec<Group> {
        let terminal = Row {
            name: names::new_tab_row("terminal"),
            label: "Terminal".into(),
            icon: Icon::SquareTerminal,
            shortcut: Some(NEW_TERMINAL),
            becomes: NewTab::Terminal,
        };
        let profiles = self.offer.profiles.iter().map(|profile| Row {
            name: names::new_tab_row(format_args!("terminal-profile:{}", profile.id)),
            label: profile.name.clone().into(),
            icon: profile.icon.unwrap_or(Icon::SquareTerminal),
            shortcut: None,
            becomes: NewTab::Profile(profile.id.clone()),
        });
        let tabs = Group {
            label: None,
            rows: vec![terminal],
        };
        let profiles = Group {
            label: Some("Terminal profiles"),
            rows: profiles.collect(),
        };
        let has_profiles = !profiles.rows.is_empty();
        [tabs]
            .into_iter()
            .chain(has_profiles.then_some(profiles))
            .collect()
    }

    fn press_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.rows.len();
        let now = self.rows.iter().position(|row| row.is_focused(window));
        let next = match (event.keystroke.key.as_str(), now) {
            ("down", None) => 0,
            ("down", Some(now)) => (now + 1) % count,
            ("up", now) => (now.unwrap_or(0) + count - 1) % count,
            _ => return,
        };
        self.rows[next].focus(window, cx);
        cx.stop_propagation();
    }

    fn draw_row(
        &self,
        row: Row,
        focus: &FocusHandle,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let colors = &theme.colors;
        let (hovered, lit) = (colors.surface2, colors.border_accent);
        let becomes = row.becomes;
        let icon = row.icon.draw(icon::MD, Sizing::Pointer);
        let label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(line_height(theme.font_sizes.base, window))
            .text_color(colors.foreground)
            .child(row.label.clone());
        let keys = row.shortcut.filter(|_| !Pointer::of(cx).is_finger());
        let keys = keys.map(|keys| keys.badge(Keyboard::of(cx), lines(window).1, theme));
        div()
            .named(row.name)
            .role(Role::Button)
            .aria_label(row.label)
            .track_focus(focus)
            .flex_none()
            .h(ROW)
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::LG)
            .border_1()
            .bg(colors.surface1)
            .hover(move |row| row.bg(hovered))
            .focus(move |row| row.bg(hovered).border_color(lit))
            .child(icon.text_color(colors.foreground_muted))
            .child(label)
            .children(keys)
            .when(!self.offer.is_making_terminal, |row| {
                row.cursor_pointer()
                    .active(|row| row.opacity(0.85))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(becomes.clone())))
            })
    }

    fn draw_list(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let mut focus = self.rows.iter();
        let groups = self.groups().into_iter().map(|group| {
            let label = group.label.map(|label| {
                div()
                    .px(px(2.))
                    .h(LABEL)
                    .text_size(theme.font_sizes.sm)
                    .line_height(LABEL)
                    .text_color(theme.colors.foreground_extra_muted)
                    .child(label)
            });
            let rows = group.rows.into_iter().zip(&mut focus);
            let rows = rows.map(|(row, focus)| self.draw_row(row, focus, window, cx));
            let rows: Vec<_> = rows.collect();
            div()
                .flex()
                .flex_col()
                .gap(BETWEEN_ROWS)
                .children(label)
                .children(rows)
        });
        div()
            .named(names::NEW_TAB_LIST)
            .flex_none()
            .w_full()
            .max_w(WIDEST)
            .flex()
            .flex_col()
            .gap(BETWEEN_GROUPS)
            .children(groups.collect::<Vec<_>>())
    }

    fn draw(&self, room: Pixels, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let groups = self.groups();
        let list = groups
            .iter()
            .map(Group::height)
            .fold(px(0.), |all, own| all + own)
            + BETWEEN_GROUPS * (groups.len() - 1);
        let above = ((room - PADDING * 2. - list) / 2.).clamp(px(0.), MOST_ABOVE);
        let space = || div().flex_none().h(above);
        div()
            .named(names::NEW_TAB_SCROLL)
            .size_full()
            .overflow_y_scroll()
            .p(PADDING)
            .flex()
            .flex_col()
            .items_center()
            .child(space())
            .child(self.draw_list(window, cx))
            .child(space())
    }
}

impl Render for NewTabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        div()
            .named(names::NEW_TAB_PAGE)
            .size_full()
            .track_focus(&self.page)
            .on_key_down(cx.listener(Self::press_key))
            // Beside the rows, a press goes back to the first one.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, cx| {
                    cx.defer_in(window, |view, window, cx| {
                        if !view.rows.iter().any(|row| row.is_focused(window)) {
                            view.focus_first(window, cx);
                        }
                    });
                }),
            )
            .child(container_query(move |size, window, cx| {
                view.update(cx, |view, cx| {
                    view.draw(size.height, window, cx).into_any_element()
                })
            }))
    }
}
