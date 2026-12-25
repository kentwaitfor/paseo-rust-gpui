//! What fills a window.

use gpui::prelude::*;
use gpui::{Context, IntoElement, Window, div};

use crate::startup::splash;
use crate::theme::{self, ActiveTheme};

/// The root of every window. The screens come into it.
pub struct Shell {
    _appearance: gpui::Subscription,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            _appearance: cx.observe_window_appearance(window, |_, window, cx| {
                theme::follow_system(window, cx);
            }),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .size_full()
            .bg(theme.colors.surface0)
            .text_color(theme.colors.foreground)
            .text_size(theme.font_sizes.base)
            .child(splash(theme))
    }
}
