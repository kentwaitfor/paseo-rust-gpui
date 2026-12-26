//! What is above and below the sessions.

use gpui::prelude::*;
use gpui::{AnyElement, Context, Div, Window, div, px};
use paseo_ui::button::{ghost_button, running_ghost_button};
use paseo_ui::font::lines;
use paseo_ui::form::WRONG;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::importing::{Notice, Problem};

use super::ImportSession;
use crate::names;

impl ImportSession {
    /// Whose sessions these are.
    pub(super) fn draw_scope(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let is_scoped = self.page.is_scoped;
        let text = match is_scoped {
            true => "This workspace".into(),
            false => format!("Sessions on {}", self.importing.target().name),
        };
        let all = is_scoped.then(|| {
            let named = (names::IMPORTING_SHOW_ALL, "Show all");
            let button = ghost_button(named, sizing, window, theme).mx(px(-8.));
            button.on_click(Box::new(cx.listener(|sheet, _, window, cx| {
                sheet.importing.show_all();
                sheet.changed(window, cx);
            })))
        });
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .named(names::IMPORTING_SCOPE)
                    .min_w_0()
                    .truncate()
                    .text_size(theme.font_sizes.sm)
                    .line_height(lines(window).1)
                    .text_color(theme.colors.foreground_muted)
                    .child(text),
            )
            .children(all)
    }

    fn draw_notice(notice: Notice, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let text = div()
            .text_size(theme.font_sizes.base)
            .line_height(lines(window).0)
            .text_color(muted)
            .child(notice.text());
        if notice != Notice::Loading {
            return text.into_any_element();
        }
        div()
            .py_2()
            .flex()
            .items_center()
            .gap_2()
            .child(spinner(names::IMPORTING_WAITS, SpinnerSize::Small, muted))
            .child(text)
            .into_any_element()
    }

    fn draw_problem(
        problem: &Problem,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let provider = problem.provider.clone();
        let named = (names::importing_retry(&provider), "Retry");
        let retry = running_ghost_button(named, problem.is_running, sizing, window, theme)
            .on_click(Box::new(cx.listener(move |sheet, _, window, cx| {
                Self::ask(sheet.importing.retry(&provider), cx);
                sheet.changed(window, cx);
            })));
        let small = || {
            div()
                .text_size(theme.font_sizes.sm)
                .line_height(lines(window).1)
        };
        let what = format!("Could not load {} sessions", problem.label);
        let why = problem.why.clone();
        div()
            .py_1()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(small().text_color(WRONG).child(what))
                    .children(
                        why.map(|why| small().text_color(theme.colors.foreground_muted).child(why)),
                    ),
            )
            .child(retry)
    }

    /// `None` if there is nothing to say.
    pub(super) fn draw_above(
        &self,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let filter = self.draw_filter(sizing, window, cx);
        let (notices, problems) = (&self.page.notices, &self.page.problems);
        if filter.is_none() && notices.is_empty() && problems.is_empty() {
            return None;
        }
        let notices = notices.iter();
        let notices: Vec<_> = notices
            .map(|notice| Self::draw_notice(*notice, window, cx))
            .collect();
        let problems = (!problems.is_empty()).then(|| {
            let rows = problems.iter();
            let rows = rows.map(|problem| Self::draw_problem(problem, sizing, window, cx));
            div()
                .named(names::IMPORTING_PROBLEMS)
                .mb_2()
                .px_3()
                .py_1()
                .rounded(radius::LG)
                .border_1()
                .border_color(cx.theme().colors.border)
                .children(rows.collect::<Vec<_>>())
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .children(filter)
                .children(notices)
                .children(problems),
        )
    }

    pub(super) fn draw_below(
        &self,
        sizing: Sizing,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if self.page.has_more {
            let more = TextButton::new(names::IMPORTING_MORE, "Load more", Look::Bare)
                .disabled(self.page.is_refreshing)
                .draw(sizing, window, cx)
                .on_click(Box::new(cx.listener(|sheet, _, window, cx| {
                    sheet.importing.load_more();
                    sheet.changed(window, cx);
                })));
            let more = div().pt_2().flex().justify_center().child(more);
            return Some(more.into_any_element());
        }
        let text = self.page.empty.clone()?;
        let theme = cx.theme();
        let drawing = Icon::Inbox.draw(icon::LG, sizing);
        let nothing = div()
            .named(names::IMPORTING_NOTHING)
            .px_4()
            .py_8()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .child(
                div()
                    .mb_1()
                    .opacity(0.6)
                    .child(drawing.text_color(theme.colors.foreground_muted)),
            )
            .child(
                div()
                    .text_center()
                    .text_size(theme.font_sizes.base)
                    .line_height(lines(window).0)
                    .text_color(theme.colors.foreground)
                    .child(text),
            );
        Some(nothing.into_any_element())
    }
}
