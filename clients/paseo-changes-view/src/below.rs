//! What is said below a list of branches.

use gpui::prelude::*;
use gpui::{Context, EventEmitter, Role, SharedString, Window, div, px};
use paseo_ui::button::ghost_button;
use paseo_ui::font::line_height;
use paseo_ui::loader::spinner_of;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::theme::ActiveTheme;

use crate::names;

/// Somebody wants it to be tried again.
pub struct Retried;

pub struct Below {
    name: Name,
    problem: Option<SharedString>,
    is_running: bool,
    can_retry: bool,
}

impl EventEmitter<Retried> for Below {}

impl Below {
    pub const fn new(name: Name) -> Self {
        Self {
            name,
            problem: None,
            is_running: false,
            can_retry: false,
        }
    }

    pub const fn is_running(&self) -> bool {
        self.is_running
    }

    pub const fn has_problem(&self) -> bool {
        self.problem.is_some()
    }

    pub fn say(
        &mut self,
        problem: Option<SharedString>,
        is_running: bool,
        can_retry: bool,
        cx: &mut Context<Self>,
    ) {
        self.can_retry = can_retry && problem.is_some();
        self.problem = problem;
        self.is_running = is_running;
        cx.notify();
    }
}

impl Render for Below {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        let ring = self.is_running.then(|| {
            let ring = spinner_of(names::BASE_RUNNING, px(20.), theme.colors.foreground_muted);
            div().w_full().flex().justify_center().child(ring)
        });
        let problem = self.problem.clone().map(|problem| {
            div()
                .named(self.name.clone())
                .role(Role::Alert)
                .aria_label(problem.clone())
                .text_size(size)
                .line_height(line_height(size, window))
                .text_color(theme.colors.destructive)
                .child(problem)
        });
        let retry = self.can_retry.then(|| {
            ghost_button(
                (names::BASES_AGAIN, "Retry"),
                sizing(window, cx),
                window,
                theme,
            )
            .w_full()
            .justify_center()
            .border_1()
            .border_color(theme.colors.border_accent)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Retried))))
        });
        div()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .children(ring)
            .children(problem)
            .children(retry)
    }
}
