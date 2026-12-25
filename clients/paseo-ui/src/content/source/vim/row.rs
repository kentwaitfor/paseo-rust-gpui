//! The row below the text, for commands and for what Vim's keys say.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Div, FontWeight, HighlightStyle, MouseButton, Role, Stateful, StyledText,
    Window, canvas, div, px, rgb,
};
use paseo_vim::{Asks, Dialog, Notice, Press, Prompt};

use super::super::Source;
use super::{Keys, common};
use crate::color::Color;
use crate::font::{line_height_in, plain_code, plain_field};
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, Scheme};

// These are the same in all themes.
const EDGE: u32 = 0xdddddd;
const MESSAGE: u32 = 0xff0000;
const HINT: u32 = 0x888888;
/// How large a browser writes in a field, and what it leaves between lines of that font, as a part of its size.
const FIELD_SIZE: f32 = 40. / 3.;
const FIELD_GAP: f32 = 0.033;

impl Source {
    pub(in super::super) fn vim_row(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dialog = match &self.keys {
            Keys::On(on) => on.vim.dialog(),
            Keys::Off | Keys::Busy(_) => None,
        };
        let Some(dialog) = dialog else {
            self.below = px(0.);
            return None;
        };
        let content = match dialog {
            Dialog::Prompt(prompt) => self.prompt(prompt, window, cx),
            Dialog::Notice(notice) => self.notice(notice, cx),
            Dialog::Recording { register, .. } => {
                let text = format!("recording @{register}");
                self.message(&text).child(text)
            }
        };
        let theme = cx.theme();
        let family = plain_code(cx);
        let size = px(self.style(cx).code_size);
        let source = cx.weak_entity();
        let measure = canvas(
            move |bounds, _, cx| {
                // It may be gone by then.
                let _ = source.update(cx, |source, _| source.below = bounds.size.height);
            },
            |_, (), _, _| {},
        );
        let row = div()
            .relative()
            .flex_none()
            .w_full()
            .px(px(10.))
            .flex()
            .when(theme.scheme == Scheme::Light, |row| {
                row.border_t_1().border_color(rgb(EDGE))
            })
            .bg(theme.colors.surface0)
            .text_color(theme.colors.foreground)
            .text_size(size)
            .line_height(line_height_in(family.clone(), size, window))
            .font_family(family)
            .child(measure.absolute().inset_0())
            .child(content.flex_1().min_w_0().min_h(size * 1.3))
            .on_key_up(cx.listener(|source, event: &gpui::KeyUpEvent, window, cx| {
                if let Some(id) = source.field().map(|field| field.id) {
                    source.press_field(id, Press::Up, &event.keystroke, window, cx);
                }
            }));
        Some(row.into_any_element())
    }

    fn name_in_row(&self, name: &str) -> Name {
        Name::of(self.name.as_str(), name)
    }

    fn prompt(&self, prompt: &Prompt, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let label = prompt.label();
        let [before, strong, _] = label;
        let label = label.concat();
        let strong = before.len()..before.len() + strong.len();
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        let shown = StyledText::new(label.clone()).with_highlights([(strong, bold)]);
        let field = self.field().map(|field| {
            let (family, size) = (plain_field(cx), px(FIELD_SIZE));
            let scale = window.scale_factor();
            let gap = px((FIELD_SIZE * FIELD_GAP * scale).round() / scale);
            let height = line_height_in(family.clone(), size, window) + gap;
            div()
                .flex_1()
                .min_w_0()
                .px(px(2.))
                .py(px(1.))
                // A line is whole points high in GPUI.
                .h(height + px(2.))
                .line_height(height)
                .font_family(family)
                .text_size(size)
                // Also where it can hardly be seen, as in the original.
                .text_color(Color::BLACK)
                .child(field.input.clone())
        });
        let hint = matches!(prompt.asks, Asks::Search(_)).then(|| {
            let is_javascript = common(cx).borrow().reads_javascript();
            let text = if is_javascript {
                "(JavaScript regexp: set pcre)"
            } else {
                "(Vim regexp: set nopcre)"
            };
            div()
                .named(self.name_in_row("vim-expressions"))
                .role(Role::Label)
                .aria_label(text)
                .flex_none()
                .cursor_pointer()
                .text_color(rgb(HINT))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|source, _, window, cx| {
                        // The field keeps the focus.
                        window.prevent_default();
                        cx.stop_propagation();
                        source.switch_expressions(window, cx);
                    }),
                )
                .child(text)
        });
        div()
            .named(self.name_in_row("vim-prompt"))
            .role(Role::Label)
            .aria_label(label)
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .child(div().flex_none().whitespace_nowrap().child(shown))
                    .children(field),
            )
            .children(hint)
    }

    fn notice(&self, notice: &Notice, cx: &mut Context<Self>) -> Stateful<Div> {
        // As in a browser, the end of the last line begins no other.
        let text = notice.text.strip_suffix('\n').unwrap_or(&notice.text);
        let lines = text.split('\n').map(|line| {
            div()
                .whitespace_nowrap()
                .text_color(rgb(MESSAGE))
                // An empty line is as high as the others.
                .child(if line.is_empty() { " " } else { line }.to_owned())
        });
        self.message(&notice.text)
            .child(div().children(lines))
            .when(notice.is_long, |message| message.child(LONG))
            .on_click(cx.listener(|source, _, window, cx| source.close_dialog(window, cx)))
    }

    fn message(&self, text: &str) -> Stateful<Div> {
        div()
            .named(self.name_in_row("vim-message"))
            .role(Role::Status)
            .aria_label(text.to_owned())
    }
}

const LONG: &str = "Press ENTER or type command to continue";
