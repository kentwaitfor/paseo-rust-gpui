//! The comments on one line, and the field in which one is written.

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, Role, Window, div, px};
use paseo_content::diff::Spot;
use paseo_review::{Comment, Editor};
use paseo_ui::button::ghost_button;
use paseo_ui::clamped::clamped;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::form;
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::sizing;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use super::Comments;
use crate::names;

/// What Paseo keeps free for each, however high they are.
const COMMENT: f64 = 72.;
const EDITOR: f64 = 132.;
const GAP: f64 = 6.;
const AROUND: f64 = 8.;

/// The room below a line.
pub fn height<'a>(comments: impl Iterator<Item = &'a Comment>, editor: Option<&Editor>) -> f64 {
    let changed = editor.and_then(|editor| editor.comment.as_ref());
    let comments = comments
        .filter(|comment| Some(&comment.id) != changed)
        .count();
    let editors = usize::from(editor.is_some());
    let gaps = (comments + editors).saturating_sub(1);
    comments as f64 * COMMENT + editors as f64 * EDITOR + gaps as f64 * GAP + 2. * AROUND
}

impl Comments {
    /// None if there is nothing about this line.
    pub(super) fn thread(
        &self,
        spot: &Spot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let key = &self.subject.as_ref()?.key;
        let comments = self.reviews.read(cx).comments(key).iter();
        let comments = comments.filter(|comment| comment.spot == *spot);
        let comments: Vec<_> = comments.cloned().collect();
        let writing = self.writing.as_ref();
        let writing = writing.filter(|writing| {
            !writing.place.in_sheet && writing.place.spot == *spot && writing.place.key == *key
        });
        let changed = writing.and_then(|writing| writing.place.comment.as_ref());
        let is_new = writing.is_some() && !comments.iter().any(|own| Some(&own.id) == changed);
        if comments.is_empty() && !is_new {
            return None;
        }
        let blocks = comments.iter().map(|comment| {
            if Some(&comment.id) == changed {
                self.editor_block(window, cx)
            } else {
                Some(self.comment(comment, window, cx))
            }
        });
        let mut blocks: Vec<_> = blocks.collect();
        if is_new {
            blocks.push(self.editor_block(window, cx));
        }
        let thread = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(GAP as f32))
            .py(px(AROUND as f32))
            .px_3()
            .children(blocks.into_iter().flatten());
        Some(thread.into_any_element())
    }

    fn comment(&self, comment: &Comment, window: &Window, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let size = theme.font_sizes.content;
        let sizing = sizing(window, cx);
        let button = |name: Name, label: &'static str, icon: Icon, color: Color, press: Press| {
            let below_mouse = theme.colors.surface3;
            let button = div()
                .named(name.clone())
                .role(Role::Button)
                .aria_label(label)
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::FULL)
                .hover(move |button| button.bg(below_mouse))
                .active(move |button| button.bg(below_mouse))
                .child(icon.draw(icon::SM, sizing).text_color(color));
            Control::new(name, button, Ring::Around(radius::FULL)).on_click(press)
        };
        let id = comment.id.clone();
        let change = cx.listener(move |comments, _, _, cx| {
            comments.with_reviews(cx, |reviews, key, shows, cx| {
                reviews.change(key, shows, &id, cx);
            });
        });
        let id = comment.id.clone();
        let delete = cx.listener(move |comments, _, _, cx| {
            comments.with_reviews(cx, |reviews, key, shows, cx| {
                reviews.delete(key, shows, &id, cx);
            });
        });
        block(cx)
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(size)
                    .line_height(size * 1.4)
                    .text_color(theme.colors.foreground)
                    .child(clamped(comment.text.clone(), 2)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap_1()
                    .child(button(
                        Name::of("review-comment-edit", comment.id.as_str()),
                        "Edit review comment",
                        Icon::Pencil,
                        theme.colors.foreground_muted,
                        Box::new(change),
                    ))
                    .child(button(
                        Name::of("review-comment-delete", comment.id.as_str()),
                        "Delete review comment",
                        Icon::Trash,
                        theme.colors.destructive,
                        Box::new(delete),
                    )),
            )
            .into_any_element()
    }

    fn editor_block(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let writing = self.writing.as_ref()?;
        let can_save = self.editor(cx).is_some_and(Editor::can_save);
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let field = form::lines_field(
            names::EDITOR_FRAME,
            &writing.field,
            theme.colors.surface1,
            theme.font_sizes.content,
            window,
            cx,
        );
        let cancel = ghost_button((names::EDITOR_CANCEL, "Cancel"), sizing, window, theme)
            .labelled(CANCEL)
            .on_click(Box::new(cx.listener(|own, _, _, cx| own.cancel(cx))));
        let save = TextButton::new(names::EDITOR_SAVE, "Comment", Look::Main)
            .small()
            .disabled(!can_save)
            .draw(sizing, window, cx)
            .labelled(SAVE)
            .on_click(Box::new(cx.listener(|own, _, _, cx| own.save(cx))));
        let block = block(cx)
            .named(names::EDITOR)
            .min_h(px(EDITOR as f32))
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(field)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap_2()
                    .child(cancel)
                    .child(save),
            );
        Some(block.into_any_element())
    }
}

pub(super) const CANCEL: &str = "Cancel review comment";
pub(super) const SAVE: &str = "Save review comment";

fn block(cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex_none()
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border_accent)
        .bg(theme.colors.surface2)
}
