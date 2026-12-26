//! The app's logo beside a text.

use gpui::prelude::*;
use gpui::{Pixels, Svg, svg};

use crate::startup::MARK;
use crate::theme::Theme;

pub fn logo(size: Pixels, theme: &Theme) -> Svg {
    svg()
        .data(MARK)
        .flex_none()
        .size(size)
        .text_color(theme.colors.foreground)
}
