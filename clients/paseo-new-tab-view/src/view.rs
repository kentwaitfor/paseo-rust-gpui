//! The page of a new tab.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, Pixels,
    Role, SharedString, Window, container_query, div, px,
};
use jiff::Zoned;
use paseo_shortcuts::Action;
use paseo_ui::ago::short;
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::{line_height, lines};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::shortcuts::{KeyHint, has_keyboard};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::names;
use crate::offer::{Chosen, End, Offer, Row};

const WIDEST: Pixels = px(380.);
const PADDING: Pixels = px(24.);
const ROW: Pixels = px(44.);
const BETWEEN_ROWS: Pixels = px(4.);
const BETWEEN_GROUPS: Pixels = px(32.);
const LABEL: Pixels = px(20.);
/// Of the space above the list, which is at most half of what the list leaves.
const MOST_ABOVE: Pixels = px(64.);

/// Each new tab has one.
pub struct NewTabView {
    offer: Offer,
    /// Tells the time where the user is.
    clock: Rc<dyn Fn(&App) -> Zoned>,
    page: FocusHandle,
    /// One for each row.
    rows: Vec<FocusHandle>,
}

impl EventEmitter<Chosen> for NewTabView {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Heading {
    None,
    Profiles,
    Archived { has_more: bool },
}

struct Group {
    heading: Heading,
    rows: Vec<Row>,
}

impl Group {
    fn height(&self) -> Pixels {
        let has_heading = self.heading != Heading::None;
        let gaps = (self.rows.len() + usize::from(has_heading)).saturating_sub(1);
        let heading = if has_heading { LABEL } else { px(0.) };
        heading + ROW * self.rows.len() + BETWEEN_ROWS * gaps
    }
}

impl NewTabView {
    pub fn new(clock: impl Fn(&App) -> Zoned + 'static, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            offer: Offer::default(),
            clock: Rc::new(clock),
            page: cx.focus_handle(),
            rows: Vec::new(),
        };
        view.make_rows(cx);
        view
    }

    pub fn offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        if self.offer != offer {
            self.offer = offer;
            self.make_rows(cx);
            cx.notify();
        }
    }

    fn make_rows(&mut self, cx: &Context<Self>) {
        let groups = self.launchers().into_iter().chain(self.archived());
        let count = groups.map(|group| group.rows.len()).sum();
        self.rows.resize_with(count, || cx.focus_handle());
    }

    /// Gives the first row the keyboard, unless it is already somewhere in the page. For the tab of
    /// the pane that has it.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        if !self.page.contains_focused(window, cx) {
            self.focus_first(window, cx);
        }
    }

    /// Does what the keys of an action do while this tab has the keyboard: the tab becomes that. False
    /// if they mean the workspace.
    pub fn answer(&mut self, action: Action, cx: &mut Context<Self>) -> bool {
        let chosen = self.offer.chosen_by(action);
        if let Some(launch) = chosen {
            cx.emit(Chosen::Launch(launch));
        }
        chosen.is_some()
    }

    fn focus_first(&self, window: &mut Window, cx: &mut App) {
        if let Some(first) = self.rows.first() {
            first.focus(window, cx);
        }
    }

    fn launchers(&self) -> Vec<Group> {
        let mut groups = vec![Group {
            heading: Heading::None,
            rows: self.offer.launches(),
        }];
        let rows = self.offer.profile_rows();
        if !rows.is_empty() {
            let heading = Heading::Profiles;
            groups.push(Group { heading, rows });
        }
        groups
    }

    fn archived(&self) -> Option<Group> {
        let rows = self.offer.archived_rows();
        let has_more = self.offer.has_more_archived();
        let heading = Heading::Archived { has_more };
        (!rows.is_empty()).then_some(Group { heading, rows })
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
        let label = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(theme.font_sizes.base)
            .line_height(line_height(theme.font_sizes.base, window))
            .text_color(colors.foreground)
            .child(row.label.clone());
        let end = row.end.and_then(|end| match end {
            End::KeysOf(action) => {
                let keys = has_keyboard(cx).then_some(KeyHint::Of(action));
                keys?.draw(lines(window).1, cx)
            }
            End::Since(then) => {
                let time = div()
                    .flex_none()
                    .text_size(theme.font_sizes.sm)
                    .line_height(lines(window).1)
                    .text_color(colors.foreground_muted);
                Some(time.child(short(then, &(self.clock)(cx)).0))
            }
        });
        let chosen = row.chosen;
        let icon = row.icon.map(|icon| icon.draw(icon::MD, Sizing::Pointer));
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
            .children(icon.map(|icon| icon.text_color(colors.foreground_muted)))
            .child(label)
            .children(end)
            .when(!row.is_disabled, |row| {
                row.cursor_pointer()
                    .active(|row| row.opacity(0.85))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(chosen.clone())))
            })
    }

    fn draw_heading(heading: Heading, cx: &Context<Self>) -> Option<Div> {
        let (label, button) = match heading {
            Heading::None => return None,
            Heading::Profiles => ("Terminal profiles", Some(Self::edit_profiles(cx))),
            Heading::Archived { has_more } => {
                let button = has_more.then(|| Self::show_all(cx));
                ("Archived agents", button)
            }
        };
        let theme = cx.theme();
        let label = div()
            .text_size(theme.font_sizes.sm)
            .line_height(LABEL)
            .text_color(theme.colors.foreground_extra_muted)
            .child(label);
        Some(
            div()
                .flex_none()
                .h(LABEL)
                .px(px(2.))
                .flex()
                .items_center()
                .justify_between()
                .child(label)
                .children(button),
        )
    }

    /// Its glyph ends where the rows do, and what lights up around it goes over that.
    fn edit_profiles(cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let lit = theme.colors.surface2;
        let glyph = Icon::Pencil.draw(icon::XS, Sizing::Pointer);
        let button = div()
            .named(names::EDIT_PROFILES)
            .role(Role::Button)
            .aria_label("Edit profiles")
            .flex_none()
            .size(LABEL)
            .mr((icon::XS - LABEL) / 2.)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::MD)
            .hover(move |button| button.bg(lit))
            .active(move |button| button.bg(lit))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Chosen::ProfileSettings)))
            .child(
                glyph
                    .text_color(theme.colors.foreground_extra_muted)
                    .opacity(0.5),
            );
        Control::new(names::EDIT_PROFILES, button, Ring::Around(radius::MD)).into_any_element()
    }

    fn show_all(cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let (lit, bright) = (theme.colors.surface2, theme.colors.foreground);
        let group = SharedString::new_static("show-all-archived");
        let label = div()
            // Without an ID, GPUI does not color its letters under a mouse.
            .id("label")
            .text_size(theme.font_sizes.sm)
            .line_height(LABEL)
            .text_color(theme.colors.foreground_muted)
            .group_hover(group.clone(), move |label| label.text_color(bright))
            .child("Show all");
        let button = div()
            .group(group)
            .named(names::SHOW_ALL_ARCHIVED)
            .role(Role::Button)
            .aria_label("Show all")
            .flex_none()
            .px_1p5()
            .py(px(2.))
            .mx(px(-6.))
            .my(px(-2.))
            .rounded(radius::MD)
            .hover(move |button| button.bg(lit))
            .active(move |button| button.bg(lit))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Chosen::AllArchived)))
            .child(label);
        Control::new(names::SHOW_ALL_ARCHIVED, button, Ring::Around(radius::MD)).into_any_element()
    }

    fn draw_group<'a>(
        &self,
        group: Group,
        focus: &mut impl Iterator<Item = &'a FocusHandle>,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let rows = group.rows.into_iter().zip(focus);
        let rows = rows.map(|(row, focus)| self.draw_row(row, focus, window, cx));
        div()
            .flex()
            .flex_col()
            .gap(BETWEEN_ROWS)
            .children(Self::draw_heading(group.heading, cx))
            .children(rows.collect::<Vec<_>>())
    }

    fn draw(&self, room: Pixels, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let groups = self.launchers();
        let gaps = BETWEEN_GROUPS * (groups.len() - 1);
        let heights = groups.iter().map(Group::height);
        let list = heights.fold(gaps, |all, own| all + own);
        let above = ((room - PADDING * 2. - list) / 2.).clamp(px(0.), MOST_ABOVE);

        let mut focus = self.rows.iter();
        let groups = groups.into_iter();
        let groups = groups.map(|group| self.draw_group(group, &mut focus, window, cx));
        let list = div()
            .named(names::LIST)
            .flex_none()
            .w_full()
            .max_w(WIDEST)
            .flex()
            .flex_col()
            .gap(BETWEEN_GROUPS)
            .children(groups.collect::<Vec<_>>());
        let archived = self.archived().map(|group| {
            self.draw_group(group, &mut focus, window, cx)
                .named(names::ARCHIVED)
                .pt(BETWEEN_GROUPS)
        });
        div()
            .named(names::SCROLL)
            .size_full()
            .overflow_y_scroll()
            .p(PADDING)
            .flex()
            .flex_col()
            .items_center()
            .child(div().flex_none().h(above))
            .child(list)
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .max_w(WIDEST)
                    .min_h(above)
                    .children(archived),
            )
    }
}

impl Render for NewTabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        div()
            .named(names::PAGE)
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
