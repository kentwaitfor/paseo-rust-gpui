//! The plan of an agent, while it waits for an answer and after it.

use gpui::prelude::*;
use gpui::{App, Div, Role, SharedString, Stateful, div, percentage, px};
use paseo_chat::Outcome;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::texts::Shelf;

/// A plan is above the details of a call, but there are never both.
const PLAN: usize = 1 << 16;

/// What the card in the chat says about a plan.
pub(crate) const fn title(outcome: Option<Outcome>) -> &'static str {
    match outcome {
        None | Some(Outcome::Pending) => "Plan",
        Some(Outcome::Approved) => "Approved plan",
        Some(Outcome::Rejected) => "Rejected plan",
        Some(Outcome::Canceled) => "Canceled plan",
    }
}

/// What is in the card of a plan. Its text opens and closes.
pub(crate) struct Plan<'a> {
    pub(crate) title: &'a str,
    pub(crate) about: Option<Div>,
    pub(crate) text: &'a str,
    pub(crate) is_open: bool,
    pub(crate) toggle_name: Name,
    pub(crate) toggle: Press,
    pub(crate) shelf: Shelf,
}

impl Plan<'_> {
    pub(crate) fn draw(self, card: Stateful<Div>, cx: &App) -> Stateful<Div> {
        let turned = if self.is_open { 0.25 } else { 0. };
        let chevron = Icon::ChevronRight
            .draw(icon::MD, Sizing::Pointer)
            .text_color(cx.theme().colors.foreground_muted)
            .with_transformation(gpui::Transformation::rotate(percentage(turned)));
        let header = div()
            .named(self.toggle_name.clone())
            .role(Role::Button)
            .aria_label(SharedString::from(self.title))
            .aria_expanded(self.is_open)
            .cursor_pointer()
            .min_h_6()
            .flex()
            .items_center()
            .gap_2()
            .child(chevron)
            .child(heading(self.title, cx));
        let header =
            Control::new(self.toggle_name, header, Ring::Around(radius::SM)).on_click(self.toggle);
        let body = self.is_open.then(|| {
            div()
                .flex()
                .flex_col()
                .gap_2()
                .children(self.about)
                .child(self.shelf.prose(PLAN, self.text))
        });
        card.gap_2().child(header).children(body)
    }
}

pub(crate) fn heading(title: &str, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .min_w_0()
        .text_size(theme.font_sizes.base)
        .line_height(px(22.))
        .text_color(theme.colors.foreground)
        .child(SharedString::from(title))
}
