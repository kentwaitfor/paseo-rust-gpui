//! What is different where the message is for a program in a terminal. It becomes an argument or a
//! command there, so the box offers nothing that only an agent understands.

use gpui::prelude::*;
use gpui::{App, Role, SharedString, div};
use paseo_ui::font;
use paseo_ui::names::Named;
use paseo_ui::theme::ActiveTheme;

use super::{LEAST, MessageBox, Purpose};
use crate::names;

/// What the user can write for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launching {
    /// Something, or nothing. An empty box says this.
    Anything(SharedString),
    /// Nothing, because this command starts as it is.
    Fixed(SharedString),
}

impl MessageBox {
    pub(super) const fn launching(&self) -> Option<&Launching> {
        match &self.feed.purpose {
            Purpose::Launch(launching) => Some(launching),
            Purpose::Send | Purpose::Create => None,
        }
    }

    pub(super) const fn fixed(&self) -> Option<&SharedString> {
        match self.launching() {
            Some(Launching::Fixed(command)) => Some(command),
            Some(Launching::Anything(_)) | None => None,
        }
    }

    pub(super) const fn placeholder(&self) -> Option<&SharedString> {
        match self.launching() {
            Some(Launching::Anything(text)) => Some(text),
            Some(Launching::Fixed(_)) | None => None,
        }
    }

    /// The command in place of the field.
    pub(super) fn draw_fixed(command: SharedString, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let size = theme.font_sizes.content;
        div()
            .named(names::FIXED)
            .role(Role::Label)
            .aria_label(command.clone())
            .min_h(LEAST)
            .w_full()
            .font_family(font::code(cx))
            .text_size(size)
            .line_height(size * 1.4)
            .text_color(theme.colors.foreground_muted)
            .child(command)
    }
}
