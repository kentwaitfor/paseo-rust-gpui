//! What stands in the place of the page when there cannot be one.

use gpui::prelude::*;
use gpui::{AnyElement, Context, FontWeight, Window, div, px};
use paseo_browser::Trouble;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::pane::BrowserPane;

/// A title and what a person can do about it.
fn words(trouble: Option<Trouble>) -> (&'static str, &'static str) {
    match trouble {
        // Paseo's words for its web page. This is one, too, or a phone.
        None => (
            "Browser is desktop-only",
            "Open this workspace in the desktop app to use the built-in browser.",
        ),
        Some(Trouble::Missing) => (
            "The browser is missing",
            "Web pages need a program that is not on this computer.",
        ),
        Some(Trouble::NoSandbox) => (
            "The browser cannot run safely here",
            "This system does not let the browser keep web pages away from your files, so it stays closed.",
        ),
        Some(Trouble::Gone) => ("The browser stopped", "Your tabs are still here."),
    }
}

impl BrowserPane {
    /// `None` is for an app without a browser.
    pub(crate) fn notice(
        &self,
        trouble: Option<Trouble>,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (title, text) = words(trouble);
        let again = trouble.map(|_| {
            TextButton::new(names::START_AGAIN, "Start again", Look::Outlined)
                .small()
                .draw(Sizing::Pointer, window, cx)
                .on_click(Box::new(cx.listener(|pane, _, _, cx| pane.start_again(cx))))
        });
        div()
            .named(names::TROUBLE)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_2()
            .p(px(24.))
            .text_center()
            .child(
                div()
                    .text_size(theme.font_sizes.base)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.colors.foreground)
                    .child(title),
            )
            .child(
                div()
                    .text_size(theme.font_sizes.sm)
                    .text_color(theme.colors.foreground_muted)
                    .child(text),
            )
            .children(again)
            .into_any_element()
    }
}
