//! What the desktop app's own daemon wrote, and what the command line tool says about it.

use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Entity, EventEmitter, SharedString, Window, div, px};
use paseo_ui::card::line;
use paseo_ui::content::{Choices, Listing, Rows, Selection, Tone, Wrapped, selectable};
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::local_daemon::Log;
use crate::names;

/// Words that a program printed, which can be selected.
struct Printed {
    listing: Entity<Listing>,
    selection: Entity<Selection>,
}

impl Printed {
    fn new<T: 'static>(text: &str, cx: &mut Context<T>) -> Self {
        let theme = cx.theme();
        let look = Wrapped {
            size: Some(theme.font_sizes.sm),
            line_height: px(18.),
            color: theme.colors.foreground_muted,
        };
        let selection = cx.new(Selection::new);
        let choices = Choices::of(cx);
        let choices = Choices {
            ui: choices.mono.clone(),
            ..choices
        };
        let rows = Rows::text(&[(text, Tone::Plain)]);
        let listing = cx.new(|cx| {
            let listing = Listing::new(rows, choices).wrapped(look);
            listing.selected_in(&selection, Default::default(), cx)
        });
        Self { listing, selection }
    }

    fn draw(&self, cx: &gpui::App) -> impl IntoElement + use<> {
        div().named(names::PRINTED).w_full().child(selectable(
            &self.selection,
            self.listing.clone(),
            cx,
        ))
    }
}

pub(crate) struct LogSheet {
    path: SharedString,
    text: Printed,
}

impl EventEmitter<Done> for LogSheet {}

impl LogSheet {
    pub(crate) fn new(log: Log, cx: &mut Context<Self>) -> Self {
        let text = if log.text.is_empty() {
            "(log file is empty)"
        } else {
            &log.text
        };
        Self {
            text: Printed::new(text, cx),
            path: log.path.into(),
        }
    }
}

impl Filling for LogSheet {
    const COVERS: [f32; 2] = [0.7, 0.92];

    fn title(&self) -> SharedString {
        "Daemon logs".into()
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn body(&mut self, _: Sizing, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let small = theme.font_sizes.sm;
        let path = div()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(theme.colors.foreground_muted)
            .child(self.path.clone());
        let body = div().flex().flex_col().gap_3().pb_2();
        body.child(path).child(self.text.draw(cx))
    }
}

pub(crate) struct StatusSheet {
    status: String,
    text: Printed,
}

impl EventEmitter<Done> for StatusSheet {}

impl StatusSheet {
    pub(crate) fn new(status: String, cx: &mut Context<Self>) -> Self {
        Self {
            text: Printed::new(&status, cx),
            status,
        }
    }
}

impl Filling for StatusSheet {
    const COVERS: [f32; 2] = [0.6, 0.85];

    fn title(&self) -> SharedString {
        "Daemon status".into()
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let close = TextButton::new(names::CLOSE_STATUS, "Close", Look::Outlined)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        // As in Paseo, nothing tells that it was copied.
        let copy = TextButton::new(names::COPY_STATUS, "Copy", Look::Second)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|sheet, _, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(sheet.status.clone()));
            })));
        let buttons = div().flex().justify_end().gap_2().child(close).child(copy);
        let body = div().flex().flex_col().gap_3().pb_2();
        body.child(self.text.draw(cx)).child(buttons)
    }
}
