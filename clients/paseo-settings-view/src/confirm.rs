//! Asks before something is removed.

use gpui::prelude::*;
use gpui::{App, Context, EventEmitter, SharedString, Task, Window, div};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use paseo_ui::card::line;

/// Ends with whether it is done. Otherwise the question stays.
pub(crate) type Act = Box<dyn Fn(&mut App) -> Task<bool>>;

pub(crate) struct Confirm {
    pub(crate) title: SharedString,
    pub(crate) text: SharedString,
    /// Of the button that does it.
    pub(crate) name: Name,
    pub(crate) act: Act,
    pub(crate) is_busy: bool,
}

impl EventEmitter<Done> for Confirm {}

impl Confirm {
    fn act(&mut self, cx: &mut Context<Self>) {
        let done = (self.act)(cx);
        self.is_busy = true;
        cx.spawn(async move |sheet, cx| {
            let is_done = done.await;
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.is_busy = false;
                if is_done {
                    cx.emit(Done);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Filling for Confirm {
    fn may_close(&self) -> bool {
        !self.is_busy
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let text = div()
            .named(names::text("confirm"))
            .text_size(size)
            .line_height(line(size, window))
            .text_color(theme.colors.foreground_muted)
            .child(self.text.clone());
        let cancel = TextButton::new(names::REMOVE_CANCEL, "Cancel", Look::Second)
            .disabled(self.is_busy)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let remove = TextButton::new(self.name.clone(), "Remove", Look::Danger)
            .disabled(self.is_busy)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.act(cx))));
        div().child(text).child(
            div()
                .mt_4()
                .flex()
                .items_center()
                .gap_2()
                .child(cancel.flex_1())
                .child(remove.flex_1()),
        )
    }
}
