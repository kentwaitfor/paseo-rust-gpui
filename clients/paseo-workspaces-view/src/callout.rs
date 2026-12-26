//! What is around the chat of a subagent that a provider runs. Nobody can write to it.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Pixels, Window, div, px};
use paseo_ui::control::Press;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_workspaces::State;

use crate::mark::{self, Backdrop};
use crate::names;
use crate::sizes::Sizes;

/// As the message box would have.
const LEAST: Pixels = px(75.);

/// The agent that a subagent belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Callout {
    /// `None` until it has a name of its own.
    pub label: Option<String>,
    pub provider: Option<String>,
    /// `None` if it is not known.
    pub state: Option<State>,
}

/// Stands in the place of the message box, with the way back to the agent.
pub fn callout(own: Callout, open: Press, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let colors = &theme.colors;
    let sizes = Sizes::new(window, cx);
    let sign = Icon::of_provider(own.provider.as_deref().unwrap_or_default());
    let backdrop = Backdrop::of_panel(names::PARENT.as_str().to_owned().into());
    let sign = (sign, icon::MD);
    let sign = mark::tab_icon(sign, colors.foreground, &backdrop, theme);
    let sign = mark::tab(sign, own.state, &backdrop, theme);
    let title = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.foreground)
        .child(own.label.unwrap_or_else(|| "Parent agent".into()));
    let button = TextButton::new(names::OPEN_PARENT, "Open parent", Look::Second)
        .icon_of(Icon::CornerUpLeft, icon::SM)
        .draw(sizes.sizing, window, cx)
        .on_click(open);
    let card = div()
        .named(names::PARENT)
        .w_full()
        .max_w(cx.theme().content_width)
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .when(!sizes.is_touch(), Styled::pr_4)
        .bg(colors.surface1)
        .border_1()
        .border_color(colors.border)
        .rounded(radius::XL2)
        .child(sign)
        .child(title)
        .child(button);
    div()
        .w_full()
        .min_h(LEAST)
        .flex_none()
        .px_4()
        .pb_4()
        .flex()
        .flex_col()
        .items_center()
        .child(card)
}

/// What there is to know about a subagent, above its chat.
pub fn subtitle(name: Name, text: String, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_none()
        .px_3()
        .py_1()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(
            div()
                .named(name)
                .truncate()
                .text_size(theme.font_sizes.sm)
                .line_height(lines(window).1)
                .text_color(theme.colors.foreground_muted)
                .child(text),
        )
}
