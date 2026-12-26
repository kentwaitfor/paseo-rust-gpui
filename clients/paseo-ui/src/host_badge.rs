//! Which machine something is on: its icon and, if the user wants that, its name.

use gpui::prelude::*;
use gpui::{Div, SharedString, div, px};

use crate::color::Color;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::theme::{Scheme, Theme, icon};

/// A color for icons and names, which every theme has in its own way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub light: Color,
    pub dark: Color,
}

impl Ink {
    pub const fn of(self, theme: &Theme) -> Color {
        match theme.scheme {
            Scheme::Light => self.light,
            Scheme::Dark => self.dark,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostBadge {
    pub machine: Icon,
    /// Muted without one.
    pub ink: Option<Ink>,
    pub name: Option<SharedString>,
}

impl HostBadge {
    /// If there is no room, its name gets shorter before anything else does. The icon stays.
    pub fn draw(self, theme: &Theme) -> Div {
        let muted = theme.colors.foreground_muted;
        let color = self.ink.map_or(muted, |ink| ink.of(theme));
        let machine = self.machine.draw(icon::XS, Sizing::Pointer).flex_none();
        let name = self.name.map(|name| {
            div()
                .min_w_0()
                .truncate()
                .text_size(theme.font_sizes.sm)
                .line_height(px(16.))
                .text_color(color)
                .child(name)
        });
        div()
            .flex()
            .items_center()
            .gap(px(3.))
            .min_w(icon::XS)
            .flex_shrink(100.)
            .child(machine.text_color(color))
            .children(name)
    }
}
