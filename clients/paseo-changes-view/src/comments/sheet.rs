//! On a phone a comment is written in a sheet, because there is no room for it below the line.

use gpui::prelude::*;
use gpui::{Context, Empty, WeakEntity, Window, div};
use paseo_content::diff::{Side, Spot};
use paseo_review::Editor;
use paseo_ui::form;
use paseo_ui::pointer::sizing;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use super::Comments;
use super::thread::{CANCEL, SAVE};
use crate::names;

pub(super) const TITLE: &str = "Review comment";

/// The line that the comment is about.
pub(super) fn subtitle(spot: &Spot) -> String {
    let sign = match spot.side {
        Side::Old => '−',
        Side::New => '+',
    };
    format!("{} · {sign}{}", spot.path, spot.number)
}

/// What is below the title of the sheet.
pub(super) struct Inside(pub WeakEntity<Comments>);

impl Render for Inside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(comments) = self.0.upgrade() else {
            return Empty.into_any_element();
        };
        let own = comments.read(cx);
        let Some(writing) = &own.writing else {
            return Empty.into_any_element();
        };
        let can_save = own.editor(cx).is_some_and(Editor::can_save);
        let theme = cx.theme();
        let field = form::lines_field(
            names::SHEET_FRAME,
            &writing.field,
            theme.colors.surface2,
            theme.font_sizes.base,
            window,
            cx,
        );
        let sizing = sizing(window, cx);
        let press = |act: fn(&mut Comments, &mut Context<Comments>)| {
            let comments = comments.clone();
            Box::new(move |_: &_, _: &mut Window, cx: &mut gpui::App| {
                comments.update(cx, act);
            })
        };
        let cancel = TextButton::new(names::SHEET_CANCEL, "Cancel", Look::Second)
            .draw(sizing, window, cx)
            .labelled(CANCEL)
            .on_click(press(Comments::cancel));
        let save = TextButton::new(names::SHEET_SAVE, "Save", Look::Main)
            .disabled(!can_save)
            .draw(sizing, window, cx)
            .labelled(SAVE)
            .on_click(press(Comments::save));
        let footer = div()
            .flex_none()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(theme.colors.border)
            .flex()
            .justify_end()
            .gap_2()
            .child(cancel)
            .child(save);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().p_6().child(field))
            .child(footer)
            .into_any_element()
    }
}
