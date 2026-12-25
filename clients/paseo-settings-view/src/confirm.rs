//! Asks before something is removed.

use gpui::prelude::*;
use gpui::{App, Context, EventEmitter, SharedString, Window, div};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use paseo_ui::card::line;

type Act = Box<dyn FnOnce(&mut App)>;

pub(crate) struct Confirm {
    pub(crate) title: SharedString,
    pub(crate) text: SharedString,
    /// Of the button that does it.
    pub(crate) name: Name,
    pub(crate) act: Option<Act>,
}

impl EventEmitter<Done> for Confirm {}

impl Filling for Confirm {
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
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let remove = TextButton::new(self.name.clone(), "Remove", Look::Danger)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| {
                if let Some(act) = this.act.take() {
                    act(cx);
                }
                cx.emit(Done);
            })));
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
