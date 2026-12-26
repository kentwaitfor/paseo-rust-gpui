//! The icon of a machine, with a dot in the corner that tells whether its daemon can be reached.

use gpui::prelude::*;
use gpui::{Div, Pixels, Stateful, div, px};

use crate::color::Color;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::Theme;

pub const HOST_ICON: Name = Name::new("host-status-icon");
pub const HOST_DOT: Name = Name::new("host-status-icon-dot");

const DOT: Pixels = px(8.);
const BEYOND: Pixels = px(2.);

/// Whether the app is connected to a daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Online,
    Connecting,
    Offline,
}

impl Reach {
    pub const fn color(self, theme: &Theme) -> Color {
        let signals = &theme.colors.signals;
        match self {
            Self::Online => signals.status_success,
            Self::Connecting => signals.status_warning,
            Self::Offline => signals.status_danger,
        }
    }

    /// Alone, without a machine.
    pub fn dot(self, theme: &Theme) -> Div {
        let dot = div().flex_none().size(DOT).rounded_full();
        dot.bg(self.color(theme))
    }

    /// For [`host_icon`]. A line in the color `behind` keeps it apart from the machine.
    pub fn corner_dot(self, behind: Color, theme: &Theme) -> Stateful<Div> {
        let dot = self.dot(theme).named(HOST_DOT);
        let dot = dot.absolute().right(-BEYOND).bottom(-BEYOND);
        dot.border_1().border_color(behind)
    }
}

/// `dot` is a [`Reach::corner_dot`]. Where what is behind changes its color, so has the dot.
pub fn host_icon(
    machine: Icon,
    dot: Stateful<Div>,
    size: Pixels,
    sizing: Sizing,
    theme: &Theme,
) -> Stateful<Div> {
    let machine = machine.draw(size, sizing);
    div()
        .named(HOST_ICON)
        .relative()
        .flex_none()
        .size(size)
        .child(machine.text_color(theme.colors.foreground_muted))
        .child(dot)
}
