//! The folders or repositories to choose from.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Div, FocusHandle, Role, ScrollHandle, Subscription, Window,
    div, px,
};
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::shortcut::{Keyboard, Shortcut};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::adding::{Notice, Page, Row, Way};

use super::{AddProject, row_name};
use crate::names;

/// Every row is as high as two lines, also one that has only one.
const TITLE: gpui::Pixels = px(18.);
const ABOUT: gpui::Pixels = px(16.);

struct Place {
    id: String,
    focus: FocusHandle,
    _focused: Subscription,
}

/// What the list needs besides its rows.
#[derive(Default)]
pub(super) struct Results {
    places: Vec<Place>,
    active: Option<usize>,
    scroll: ScrollHandle,
}

impl Results {
    pub(super) fn has_focus(&self, window: &Window) -> bool {
        (self.places.iter()).any(|place| place.focus.is_focused(window))
    }
}

impl AddProject {
    /// Keeps the active row in view.
    pub(super) fn follow_rows(&mut self, page: &Page, window: &mut Window, cx: &mut Context<Self>) {
        let ids = page.rows.iter().map(|row| &row.id);
        let is_same = ids.eq(self.results.places.iter().map(|place| &place.id));
        if !is_same {
            let mut before = std::mem::take(&mut self.results.places);
            let places = page.rows.iter().map(|row| {
                // A row that moves keeps the keyboard.
                if let Some(at) = before.iter().position(|place| place.id == row.id) {
                    return before.swap_remove(at);
                }
                let (id, focus) = (
                    row.id.clone(),
                    cx.focus_handle().tab_index(0).tab_stop(true),
                );
                let own = id.clone();
                Place {
                    id,
                    _focused: cx.on_focus(&focus, window, move |_, window, cx| {
                        let own = own.clone();
                        // It is told while the window draws, when a change would not be noticed.
                        cx.defer_in(window, move |sheet, window, cx| {
                            sheet.adding.pick(&own);
                            sheet.changed(window, cx);
                        });
                    }),
                    focus,
                }
            });
            self.results.places = places.collect();
        }
        if let Some(active) = page.active
            && (!is_same || self.results.active != page.active)
        {
            self.results.scroll.scroll_to_item(active);
        }
        self.results.active = page.active;
    }

    fn draw_notice(
        &self,
        notice: &Notice,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let (text, color) = match notice {
            Notice::Pending => ("Searching...".into(), muted),
            Notice::Empty(text) => ((*text).into(), muted),
            Notice::Problem(why) => {
                let why = gpui::SharedString::from(why.clone());
                (why, theme.colors.signals.status_danger)
            }
        };
        let searches = matches!(notice, Notice::Pending);
        card(cx)
            .named(names::ADDING_NOTICE)
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .p_4()
            .children(searches.then(|| spinner_of(names::ADDING_SEARCHES, px(14.), muted)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .line_clamp(2)
                    .text_size(theme.font_sizes.base)
                    .line_height(lines(window).0)
                    .text_color(color)
                    .child(text),
            )
    }

    fn draw_row(
        &self,
        (at, count): (usize, usize),
        row: &Row,
        is_active: bool,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let is_disabled = self.adding.is_running();
        let way = self.adding.way();
        let icon = match way {
            Way::Clone => Icon::GitHub,
            Way::Existing | Way::NewFolder => Icon::Folder,
        };
        let has_keyboard = !Pointer::of(cx).is_finger();
        let mark = is_active.then(|| {
            if has_keyboard {
                let (_, line) = lines(window);
                Shortcut::alone("⏎")
                    .badge(Keyboard::of(cx), line, theme)
                    .into_any_element()
            } else {
                let check = Icon::Check.draw(icon::MD, sizing);
                check.text_color(colors.accent).into_any_element()
            }
        });
        let place = self.results.places.iter().find(|place| place.id == row.id);
        let focus = place.map(|place| place.focus.clone());
        let has_ring = window.last_input_was_keyboard()
            && focus.as_ref().is_some_and(|focus| focus.is_focused(window));
        let back = colors.surface2;
        let id = row.id.clone();
        // Inside the line of the card.
        let corner = radius::LG - px(1.);
        div()
            .named(row_name(way, &row.id))
            .role(Role::Button)
            .aria_label(row.title.clone())
            .aria_selected(is_active)
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .min_h(px(24.) + TITLE + ABOUT)
            .px_4()
            .py_3()
            .gap_3()
            .when(at == 0, |row| row.rounded_t(corner))
            .when(at + 1 == count, |row| row.rounded_b(corner))
            .when(at > 0, |row| row.border_t_1().border_color(colors.border))
            .when(is_active, |row| row.bg(back))
            .when(!is_disabled, |row| {
                row.cursor_pointer()
                    .hover(move |row| row.bg(back))
                    .when_some(focus.as_ref(), |row, focus| row.track_focus(focus))
                    .on_click(cx.listener(move |sheet, event: &ClickEvent, window, cx| {
                        // By a key, it has the focus and is picked already.
                        if !event.is_keyboard() {
                            sheet.adding.pick(&id);
                            sheet.changed(window, cx);
                        }
                    }))
            })
            .child(
                div().flex_none().w_4().flex().justify_center().child(
                    icon.draw(icon::MD, sizing)
                        .text_color(colors.foreground_muted),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(theme.font_sizes.base)
                            .line_height(TITLE)
                            .text_color(colors.foreground)
                            .child(row.title.clone()),
                    )
                    .children(
                        row.about
                            .clone()
                            .filter(|about| !about.is_empty())
                            .map(|about| {
                                div()
                                    .truncate()
                                    .text_size(theme.font_sizes.sm)
                                    .line_height(ABOUT)
                                    .text_color(colors.foreground_muted)
                                    .child(about)
                            }),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .min_w_6()
                    .flex()
                    .justify_end()
                    .children(mark),
            )
            .children(has_ring.then(|| {
                let ring = div().absolute().top_0().right_0().bottom_0().left_0();
                ring.border_2().border_color(colors.ring)
            }))
            .into_any_element()
    }

    pub(super) fn draw_results(
        &self,
        page: &Page,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let count = page.rows.len();
        let notice = page
            .notice
            .as_ref()
            .filter(|notice| count == 0 || matches!(notice, Notice::Problem(_)));
        let rows = page.rows.iter().enumerate().map(|(at, row)| {
            let is_active = page.active == Some(at);
            self.draw_row((at, count), row, is_active, sizing, window, cx)
        });
        let list = (count > 0).then(|| {
            card(cx).flex_shrink(1.).min_h_0().flex().flex_col().child(
                div()
                    .named(names::ADDING_RESULTS)
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.results.scroll)
                    .children(rows),
            )
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .children(notice.map(|notice| self.draw_notice(notice, window, cx)))
            .children(list)
    }
}

fn card(cx: &Context<AddProject>) -> Div {
    let colors = &cx.theme().colors;
    div()
        .overflow_hidden()
        .rounded(radius::LG)
        .border_1()
        .border_color(colors.border)
        .bg(colors.surface1)
}
