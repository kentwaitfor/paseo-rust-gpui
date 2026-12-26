//! What there is to see in place of something that is not there yet.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Role, Stateful, Window, div, px};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::line_height;
use paseo_ui::layout::Viewport;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;

fn middle() -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
}

pub(crate) fn loading(name: Name, label: &'static str, cx: &App) -> Stateful<Div> {
    let color = cx.theme().colors.foreground_muted;
    middle()
        .px_6()
        .child(spinner(names::SPINNER, SpinnerSize::Small, color))
        .named(name)
        .role(Role::Status)
        .aria_label(label)
}

/// Paseo leaves the look of this text to the browser.
pub(crate) fn no_folder(window: &Window, cx: &App) -> Stateful<Div> {
    let size = cx.theme().font_sizes.base;
    middle()
        .p_4()
        .text_size(size)
        .line_height(line_height(size, window))
        .child("Workspace directory not found.")
        .named(names::FOLDER_MISSING)
}

pub(crate) fn failed(why: String, retry: Press, window: &Window, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let base = theme.font_sizes.base;
    let button = button(names::CHAT_RETRY, "Retry", window, cx);
    middle()
        .named(names::CHAT_FAILED)
        .text_center()
        .text_size(base)
        .line_height(line_height(base, window))
        .text_color(theme.colors.foreground_muted)
        .child("Failed to load agent")
        .child(div().mt_2().max_w_full().child(why))
        .child(div().mt_4().child(button.on_click(retry)))
}

/// The usual one, in the size of the text around it.
pub(crate) fn button(name: Name, label: &'static str, window: &Window, cx: &App) -> Control {
    let theme = cx.theme();
    let size = window.viewport_size();
    let (height, padding) = match Viewport::new(size.width.into(), size.height.into()).is_compact()
    {
        true => (px(44.), px(24.)),
        false => (px(32.), px(16.)),
    };
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .h(height)
        .px(padding + px(1.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(radius::FULL)
        .bg(theme.colors.surface3)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.colors.foreground)
        .active(|button| button.opacity(0.85))
        .child(label);
    Control::new(name, button, Ring::Around(radius::FULL))
}
