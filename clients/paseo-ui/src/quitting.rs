//! What covers the window while the app waits for its daemon to end.

use gpui::prelude::*;
use gpui::{IntoElement, Role, Window, div};

use crate::font::lines;
use crate::loader::{SpinnerSize, spinner};
use crate::names::{Name, Named, QUITTING};
use crate::theme::Theme;

const TITLE: &str = "Quitting Paseo...";
const DETAIL: &str = "Stopping the local daemon.";

pub(crate) fn quitting(window: &Window, theme: &Theme) -> impl IntoElement + use<> {
    let muted = theme.colors.foreground_muted;
    let turning = Name::of(QUITTING.as_str(), "spinner");
    div()
        .named(QUITTING)
        .role(Role::Status)
        .aria_label(format!("{TITLE} {DETAIL}"))
        .absolute()
        .inset_0()
        // Nothing below it can be used any more.
        .occlude()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .bg(theme.colors.surface1)
        .line_height(lines(window).0)
        .child(spinner(turning, SpinnerSize::Large, muted))
        .child(TITLE)
        .child(div().text_color(muted).child(DETAIL))
}
