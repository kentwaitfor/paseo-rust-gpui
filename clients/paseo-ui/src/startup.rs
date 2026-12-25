//! What shows while the app starts.

use gpui::prelude::*;
use gpui::{IntoElement, MouseButton, Role, Window, div, px, svg};

use crate::names::{Named, STARTUP_SPLASH};
use crate::theme::Theme;

/// The logo as Paseo draws it everywhere else.
pub(crate) const MARK: &[u8] = include_bytes!("../assets/paseo.svg");

/// Paseo's web page and desktop app start with an older drawing of the logo than its phone app.
const LOGO: &[u8] = if cfg!(target_os = "ios") {
    MARK
} else {
    include_bytes!("../assets/startup.svg")
};

/// Paseo also lets a light run over the logo. That is still missing.
pub(crate) fn splash(theme: &Theme) -> impl IntoElement {
    // On a phone it takes over from the launch screen, whose logo is larger and centered by eye.
    let (size, nudge) = if cfg!(target_os = "ios") {
        (px(182.), px(-4.))
    } else {
        (px(96.), px(0.))
    };
    div()
        .named(STARTUP_SPLASH)
        .role(Role::Image)
        .aria_label("Paseo")
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_8()
        .bg(theme.colors.surface0)
        .on_mouse_down(MouseButton::Left, |_, window: &mut Window, _| {
            window.start_window_move();
        })
        .child(
            div().relative().left(nudge).child(
                svg()
                    .data(LOGO)
                    .size(size)
                    .text_color(theme.colors.foreground),
            ),
        )
}
