//! A button that is only text, and what the next message does with it.

use gpui::prelude::*;
use gpui::{App, FontWeight, Role, SharedString, Stateful, Window, div, px};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::message_box::BoxEvent;
use crate::names;
use crate::waiting::Tell;

/// Its text takes the size and the color of what is around it.
pub(crate) fn quiet_button(
    (name, label): (Name, &'static str),
    sizing: Sizing,
    cx: &App,
) -> Control {
    let color = cx.theme().colors.foreground;
    let height = match sizing {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    };
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .h(height)
        .px(px(13.))
        .flex()
        .items_center()
        .rounded(radius::FULL)
        .font_weight(FontWeight::MEDIUM)
        .hover(move |style| style.text_color(color))
        .active(|style| style.opacity(0.85))
        .child(label);
    Control::new(name, button, Ring::Around(radius::FULL))
}

/// Says that the agent goes on with another provider, and lets the user cancel that.
pub(crate) fn switch(
    what: SharedString,
    sizing: Sizing,
    tell: &Tell,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let glyph = Icon::ArrowRightLeft.draw(icon::SM, Sizing::Pointer);
    let what = div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(glyph.text_color(theme.colors.foreground_muted))
        .child(div().flex_1().min_w_0().truncate().child(what));
    let tell = tell.clone();
    let cancel = quiet_button((names::SWITCH_CANCEL, "Cancel"), sizing, cx)
        .on_click(Box::new(move |_, _, cx| tell(BoxEvent::CancelSwitch, cx)));
    div()
        .named(names::SWITCH)
        .flex_none()
        .pl_3()
        .pr(px(6.))
        .py_1()
        .flex()
        .items_center()
        .gap_2()
        .rounded(radius::MD)
        .border_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface1)
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(theme.colors.foreground_muted)
        .child(what)
        .child(cancel)
}
