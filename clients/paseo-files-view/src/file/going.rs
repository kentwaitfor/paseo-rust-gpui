//! The row below an editor that asks for a line to go to. It is the one of CodeMirror, small letters included.

use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Entity, Focusable, KeyDownEvent, Pixels, Role, Stateful, Subscription,
    Window, black, div, linear_color_stop, linear_gradient, px,
};
use paseo_ui::color::Color;
use paseo_ui::content::Source;
use paseo_ui::control::{Control, Ring};
use paseo_ui::names::{Name, Named};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, Scheme};
use paseo_ui::tight::tight;

use super::FileView;
use crate::names;

/// What browsers write into fields and on buttons, if a page does not say.
const FAMILY: &str = if cfg!(target_os = "linux") {
    "Liberation Sans"
} else {
    "Arial"
};
const HEIGHT: Pixels = px(15.36);
const FIELD: gpui::Size<Pixels> = gpui::Size {
    width: px(97.2),
    height: px(12.2),
};
const GO: Pixels = px(28.13);
const EDGE: Color = Color::hex(0x888888);

pub(super) struct Going {
    field: Entity<TextField>,
    _heard: Subscription,
}

impl FileView {
    pub(super) fn ask_for_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.searchable() else {
            return;
        };
        let line = source.read(cx).cursor().line.to_string();
        if self.going.is_none() {
            let name = names::FILE_LINE_FIELD;
            let field = cx.new(|cx| TextField::new(name, "Go to line", Kind::Line, window, cx));
            let hear = |file: &mut Self,
                        _: &Entity<TextField>,
                        event: &TextFieldEvent,
                        window: &mut Window,
                        cx: &mut Context<Self>| match event {
                TextFieldEvent::Return => file.go_to_line(window, cx),
                TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
                _ => {}
            };
            self.going = Some(Going {
                _heard: cx.subscribe_in(&field, window, hear),
                field,
            });
            cx.notify();
        }
        if let Some(Going { field, .. }) = &self.going {
            field.update(cx, |field, cx| {
                field.set_text(&line, window, cx);
                field.select(0..line.len(), window, cx);
                field.focus(window, cx);
            });
        }
    }

    fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Going { field, .. }) = &self.going else {
            return;
        };
        let written = field.read(cx).text().to_owned();
        if let Some(source) = self.stop_going(window, cx) {
            source.update(cx, |source, cx| source.go_to(&written, cx));
        }
    }

    fn stop_going(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<Source>> {
        self.going = None;
        cx.notify();
        let source = self.searchable()?;
        let focus = source.read(cx).focus().clone();
        focus.focus(window, cx);
        Some(source)
    }

    pub(super) fn line_dialog(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let Going { field, .. } = self.going.as_ref()?;
        let theme = cx.theme();
        let colors = &theme.colors;
        let is_light = theme.scheme == Scheme::Light;
        let letters = field.read(cx);
        let has_ring = letters.focus_handle(cx).is_focused(window);
        // One that was only there for a mouse has none, but a field always shows it.
        let ring = has_ring.then(|| {
            div()
                .absolute()
                .inset(px(-5.))
                .border_2()
                .border_color(colors.ring)
        });
        let edge = Color::hex(if is_light { 0xc0c0c0 } else { 0x555555 });
        let field = div()
            .relative()
            .flex_none()
            .w(FIELD.width)
            .h(FIELD.height)
            // All letters stand on one line, and those in the field are the smallest.
            .mt(px(2.22))
            .px(px(3.36))
            .flex()
            .items_center()
            .border_1()
            .border_color(edge)
            .when(is_light, |field| field.bg(gpui::white()))
            .font_family(FAMILY)
            .text_size(px(6.72))
            .line_height(px(7.5))
            .child(field.clone())
            .children(ring);
        let shades = if is_light {
            [0xeff1f5, 0xd9d9df]
        } else {
            [0x393939, 0x111111]
        };
        let [above, below] = shades.map(Color::hex);
        let go = named_button(names::FILE_LINE_GO, "go")
            .w(GO)
            .h(HEIGHT)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(1.))
            .border_1()
            .border_color(EDGE)
            .bg(linear_gradient(
                180.,
                linear_color_stop(above, 0.),
                linear_color_stop(below, 1.),
            ))
            .font_family(FAMILY)
            .text_size(px(8.4))
            .line_height(px(10.))
            .child("go");
        let go = Control::new(names::FILE_LINE_GO, go, Ring::Around(px(1.)))
            .cursor_default()
            .on_click(Box::new(cx.listener(|file, _: &ClickEvent, window, cx| {
                file.go_to_line(window, cx);
            })));
        let close = named_button(names::FILE_LINE_CLOSE, "close")
            .text_size(px(14.))
            .line_height(px(15.5))
            // It is black in all themes.
            .text_color(black())
            .child("×");
        let close = Control::new(names::FILE_LINE_CLOSE, close, Ring::Around(px(0.)))
            .cursor_default()
            .on_click(Box::new(cx.listener(|file, _: &ClickEvent, window, cx| {
                file.stop_going(window, cx);
            })));
        let row = div()
            .h(HEIGHT)
            .flex()
            .items_start()
            .child(
                div()
                    .flex_none()
                    .mt(px(2.85))
                    .text_size(px(9.6))
                    .line_height(px(11.))
                    .child(tight("Go to line:\u{a0}")),
            )
            .child(field)
            .child(div().flex_none().w(px(7.2)))
            .child(go)
            .on_key_down(cx.listener(|file, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    file.stop_going(window, cx);
                }
            }));
        Some(
            div()
                .named(names::FILE_LINE)
                .role(Role::Group)
                .relative()
                .flex_none()
                .w_full()
                .pt(px(2.))
                .pr(px(19.))
                .pb(px(4.))
                .pl(px(6.))
                .when(is_light, |row| {
                    row.border_t_1().border_color(Color::hex(0xdddddd))
                })
                .bg(colors.surface0)
                .text_color(colors.foreground)
                .font_family(self.choices.mono.clone())
                .child(row)
                .child(div().absolute().top(px(3.)).right(px(4.)).child(close)),
        )
    }
}

fn named_button(name: Name, label: &'static str) -> Stateful<gpui::Div> {
    div()
        .named(name)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
}
