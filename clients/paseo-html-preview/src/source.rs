//! What a system shows that has no web pages.

use gpui::prelude::*;
use gpui::{Context, Entity, Window, div};
use paseo_content::markdown::prepare::{Growth, Options};
use paseo_ui::content::{Choices, Density, Markdown, Place, Selection, selectable};
use paseo_ui::layout::Viewport;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::ActiveTheme;

use crate::view::PREVIEW;

/// Paseo's own words, from its build for GPUI.
const NOTICE: &str = "HTML rendering is not available in GPUI. Showing source.";

/// What is in the file, below a line that says why.
pub struct HtmlSource {
    html: String,
    code: Entity<Markdown>,
    selection: Entity<Selection>,
}

impl HtmlSource {
    pub fn new(html: &str, cx: &mut Context<Self>) -> Self {
        let selection = cx.new(Selection::new);
        let code = cx.new(|cx| {
            let text = fenced(html);
            let (options, choices) = (Options::default(), Choices::of(cx));
            let code = Markdown::new(&text, options, choices, Density::default());
            code.selected_in(&selection, Place::default(), cx)
        });
        Self {
            html: html.to_owned(),
            code,
            selection,
        }
    }

    /// The file changed.
    pub fn show(&mut self, html: &str, cx: &mut Context<Self>) {
        if self.html != html {
            html.clone_into(&mut self.html);
            self.code.update(cx, |code, cx| {
                let options = Options::default();
                code.set_source(&fenced(html), Growth::Complete, options, cx);
            });
        }
    }
}

/// As a block of code that nothing in the file can end.
fn fenced(html: &str) -> String {
    let longest = html.split(|letter| letter != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or_default().max(2) + 1);
    format!("{fence}html\n{html}\n{fence}")
}

impl Render for HtmlSource {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let density = Density {
            is_narrow: Viewport::new(size.width.into(), size.height.into()).is_compact(),
            ..Density::default()
        };
        self.code
            .update(cx, |code, cx| code.set_look(Choices::of(cx), density, cx));
        let theme = cx.theme();
        let notice = div()
            .named(Name::of(PREVIEW.as_str(), "notice"))
            .mb_2()
            .text_size(theme.font_sizes.sm)
            .text_color(theme.colors.foreground_muted)
            .child(NOTICE);
        let page = div()
            .named(PREVIEW)
            .size_full()
            .overflow_y_scroll()
            .child(notice)
            .child(self.code.clone());
        selectable(&self.selection, page, cx)
    }
}
