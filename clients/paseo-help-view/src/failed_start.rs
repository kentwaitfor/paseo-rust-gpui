//! What fills the window when the app's own daemon did not start, and no other can be reached.

use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, Entity, EventEmitter, FontWeight, Role, SharedString, Window, div, px,
};
use paseo_ui::content::{Choices, Listing, Rows, Selection, Tone, selectable};
use paseo_ui::font::{self, lines};
use paseo_ui::icon::Icon;
use paseo_ui::logo::logo;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::help::ISSUE;
use crate::names;

const GUIDE: &str = "https://paseo.sh/docs";

/// The end of the daemon's log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Log {
    pub path: String,
    pub text: String,
}

impl Log {
    /// For somebody who can help. Without a text there is only what the screen says.
    fn copied(&self) -> String {
        if self.path.is_empty() {
            return self.shown().to_owned();
        }
        format!("{}\n\n{}", self.path, self.text)
    }

    fn shown(&self) -> &str {
        if self.text.is_empty() {
            "No daemon logs available."
        } else {
            &self.text
        }
    }
}

/// The user wants the daemon to be started once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retry;

pub struct FailedStart {
    why: SharedString,
    log: Log,
    listing: Entity<Listing>,
    selection: Entity<Selection>,
}

impl EventEmitter<Retry> for FailedStart {}

impl FailedStart {
    pub fn new(why: impl Into<SharedString>, log: Log, cx: &mut Context<Self>) -> Self {
        let selection = cx.new(Selection::new);
        let rows = Rows::text(&[(log.shown(), Tone::Plain)]);
        let choices = Choices::of(cx);
        let listing = cx.new(|cx| {
            let listing = Listing::new(rows, choices);
            listing.selected_in(&selection, Default::default(), cx)
        });
        Self {
            why: why.into(),
            log,
            listing,
            selection,
        }
    }

    fn log(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme();
        div()
            .h(px(200.))
            .rounded(radius::XL)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface1)
            .overflow_hidden()
            .child(
                div()
                    .named(names::START_LOG)
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        // A long line does not wrap, and its end can't be seen.
                        div().p_4().overflow_x_hidden().child(selectable(
                            &self.selection,
                            self.listing.clone(),
                            cx,
                        )),
                    ),
            )
    }

    fn buttons(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement + use<> {
        let sizing = sizing(window, cx);
        let button = |name: Name, label, look, icon| {
            TextButton::new(name, label, look)
                .icon_of(icon, px(16.))
                .draw(sizing, window, cx)
        };
        let copied = self.log.copied();
        let copy = button(names::START_COPY, "Copy logs", Look::Second, Icon::Copy);
        let copy = copy.on_click(Box::new(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        }));
        let issue = button(
            names::START_ISSUE,
            "Open GitHub issue",
            Look::Outlined,
            Icon::TriangleAlert,
        );
        let issue = issue.on_click(Box::new(|_, _, cx| cx.open_url(ISSUE)));
        let guide = button(names::START_GUIDE, "Docs", Look::Outlined, Icon::BookOpen);
        let guide = guide.on_click(Box::new(|_, _, cx| cx.open_url(GUIDE)));
        let retry = button(names::START_RETRY, "Retry", Look::Main, Icon::RotateCw);
        let retry = retry.on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Retry))));
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .children([copy, issue, guide, retry])
    }
}

impl Render for FailedStart {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (line, _) = lines(window);
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let head = div()
            .flex()
            .flex_col()
            .items_start()
            .child(logo(px(64.), theme))
            .child(
                div()
                    .named(names::START_TITLE)
                    .role(Role::Heading)
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_height(line)
                    .child("Something went wrong"),
            );
        let text = "The local server failed to start. If this keeps happening, please report the \
            issue on GitHub and include the logs below.";
        let why = div()
            .named(names::START_PROBLEM)
            .role(Role::Alert)
            .aria_label(self.why.clone())
            .font_family(font::code(cx))
            .text_size(theme.font_sizes.code)
            .line_height(px(20.))
            .text_color(theme.colors.destructive)
            .child(self.why.clone());
        let path = (!self.log.path.is_empty()).then(|| {
            div()
                .line_height(line)
                .text_color(muted)
                .child(SharedString::from(self.log.path.clone()))
        });
        let content = div()
            .w_full()
            .max_w(px(720.))
            .flex()
            .flex_col()
            .gap_6()
            .child(head)
            .child(div().line_height(px(22.)).text_color(muted).child(text))
            .child(why)
            .children(path)
            .child(self.log(cx))
            .child(self.buttons(window, cx));
        div()
            .named(names::FAILED_START)
            .size_full()
            .bg(theme.colors.surface0)
            .child(
                div()
                    .id("failed-start-page")
                    .size_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .p_8()
                            .pt_16()
                            .child(content),
                    ),
            )
    }
}
