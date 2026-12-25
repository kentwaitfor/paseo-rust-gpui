//! The list of all prompts of a long chat.

use std::ops::Range;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, Div, Entity, FontFeatures, Pixels, Role, ScrollHandle, Stateful,
    Window, div, px,
};
use paseo_chat::outline::{LINE, PADDING, Prompt, Ticks};
use paseo_ui::control::{Control, Ring};
use paseo_ui::font;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};

use super::rail::Rail;
use crate::names;

pub(super) struct Lines<'a> {
    pub(super) prompts: &'a [Prompt],
    /// The one that the user reads.
    pub(super) current: Option<usize>,
    /// Those of the tick where the mouse is.
    pub(super) hovered: Range<usize>,
    /// The list shows what the ticks point at.
    pub(super) follows: bool,
    pub(super) scroll: &'a ScrollHandle,
    pub(super) place: Bounds<Pixels>,
}

impl Lines<'_> {
    pub(super) fn draw(&self, view: &Entity<Rail>, window: &Window, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let ticks = Ticks::of(self.prompts.len());
        let at = -self.scroll.offset().y;
        let drawn = ticks.drawn_lines(at.into(), self.place.size.height.into());
        #[expect(clippy::cast_precision_loss, reason = "no list is so long")]
        let above = px(drawn.start as f32 * LINE);
        let lines = drawn.map(|line| self.draw_line(line, view, window, cx));
        let content = div().py(px(PADDING)).child(
            div()
                .h(px(ticks.lines_height()))
                .child(div().h(above))
                .children(lines),
        );
        div()
            .named(names::OUTLINE_LIST)
            .role(Role::ListBox)
            .aria_label("Conversation prompts")
            .absolute()
            .left(self.place.left())
            .top(self.place.top())
            .w(self.place.size.width)
            .h(self.place.size.height)
            .occlude()
            .overflow_hidden()
            .rounded(radius::LG)
            .border_1()
            .border_color(theme.colors.border_accent)
            .bg(theme.colors.surface1)
            .shadow(vec![theme.shadows.md.cast()])
            .child(
                div()
                    .id("lines")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(self.scroll)
                    .child(content),
            )
    }

    fn draw_line(&self, line: usize, view: &Entity<Rail>, window: &Window, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let colors = &theme.colors;
        let prompt = &self.prompts[line];
        let is_current = self.current == Some(line);
        let is_bright = is_current || self.follows && self.hovered.contains(&line);
        let color = if is_bright {
            colors.foreground
        } else if self.follows {
            colors.foreground_extra_muted
        } else {
            colors.foreground_muted
        };
        let mark = is_current.then(|| {
            div()
                .w(px(8.))
                .h(px(2.))
                .rounded(radius::FULL)
                .bg(colors.foreground)
        });
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let features = FontFeatures(Arc::new(vec![("tnum".into(), 1)]));
        let mut number = div()
            .flex_none()
            .min_w(px(26.))
            .text_right()
            .text_size(small)
            .line_height(font::line_height(small, window))
            .text_color(colors.foreground_extra_muted)
            .child((line + 1).to_string());
        number.text_style().font_features = Some(features);
        let title = div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(base)
            .line_height(font::line_height(base, window))
            .child(prompt.preview.to_string());
        let (bright, hovered, edge) = (colors.foreground, colors.surface2, colors.border_focus);
        let name = names::outline_row(prompt.seq);
        let row = div()
            .named(name.clone())
            .role(Role::ListBoxOption)
            .aria_selected(is_current)
            .aria_label(format!(
                "{} of {}: {}",
                line + 1,
                self.prompts.len(),
                prompt.preview
            ))
            .h(px(LINE))
            .mx_1()
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(radius::MD)
            .text_color(color)
            .hover(move |row| row.bg(hovered).text_color(bright))
            .focus_visible(move |row| row.bg(hovered).text_color(bright).border_color(edge))
            .child(div().flex_none().w(px(10.)).children(mark))
            .child(title)
            .child(number);
        let (view, seq) = (view.clone(), prompt.seq);
        Control::new(name, row, Ring::Missing)
            .on_click(Box::new(move |_, _, cx| {
                view.update(cx, |rail, cx| rail.choose(seq, cx));
            }))
            .into_any_element()
    }
}
