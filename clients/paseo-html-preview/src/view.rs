//! The preview in a tab of a file.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Role, Window, div};
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::ActiveTheme;

use crate::document::Document;
use crate::page::{self, Page};

/// Paseo's test ID.
pub const PREVIEW: Name = Name::new("file-html-preview");

const IS_DESKTOP: bool = cfg!(any(target_os = "macos", target_os = "linux"));

/// Keep it while something else is shown in its place, so that the page goes on where it was.
pub struct HtmlPreview {
    document: Document,
    page: Rc<dyn Page>,
}

impl HtmlPreview {
    /// `None` if this system can't show pages. [`HtmlSource`](crate::HtmlSource) is for that.
    ///
    /// It can only be in this window.
    pub fn new(html: &str, window: &mut Window, cx: &mut App) -> Option<Self> {
        Some(Self::on(page::of_this_system(window, cx)?, html))
    }

    /// With another page than that of the system, for tests.
    pub fn on(page: Rc<dyn Page>, html: &str) -> Self {
        let document = Document::new(html);
        load(&*page, &document);
        Self { document, page }
    }

    /// The file changed.
    pub fn show(&mut self, html: &str, cx: &mut Context<Self>) {
        let document = Document::new(html);
        if self.document != document {
            load(&*self.page, &document);
            self.document = document;
            cx.notify();
        }
    }
}

fn load(page: &dyn Page, document: &Document) {
    if !is_too_large(document) {
        page.load(document);
    }
}

fn is_too_large(document: &Document) -> bool {
    IS_DESKTOP && document.is_too_large_for_desktops()
}

impl Render for HtmlPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        match is_too_large(&self.document) {
            false => div()
                .size_full()
                // Where the page itself can't be, such as below a menu.
                .bg(gpui::white())
                .child(self.page.clone().element()),
            true => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .text_size(theme.font_sizes.base)
                .text_color(theme.colors.foreground_muted)
                .child(
                    div()
                        .named(Name::of(PREVIEW.as_str(), "too-large"))
                        .role(Role::Status)
                        .text_center()
                        .child("This file is too large to display"),
                ),
        }
    }
}
