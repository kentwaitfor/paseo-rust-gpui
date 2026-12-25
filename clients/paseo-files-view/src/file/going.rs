//! The rows below an editor that ask for a line to go to. They are those of CodeMirror, small letters included.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable, KeyDownEvent, Pixels, Role, Stateful,
    Subscription, Window, black, div, linear_color_stop, linear_gradient, px,
};
use paseo_content::source::going::Origin;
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
    /// The smallest number that no other one has.
    id: usize,
    origin: Origin,
    field: Entity<TextField>,
    _heard: Subscription,
}

impl FileView {
    /// Asks once more if somebody was asked already, as the original does.
    pub(super) fn ask_for_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(source) = self.searchable() else {
            return;
        };
        let origin = source.read(cx).origin();
        let line = origin.line().to_string();
        let is_free = |id: &usize| self.going.iter().all(|going| going.id != *id);
        let id = (0..).find(is_free).unwrap_or_default();
        let name = names::file_line_field(id);
        let field = cx.new(|cx| {
            let mut field = TextField::new(name, "Go to line", Kind::Line, window, cx);
            field.set_text(&line, window, cx);
            field.select(0..line.len(), window, cx);
            field.focus(window, cx);
            field
        });
        let hear = move |file: &mut Self,
                         _: &Entity<TextField>,
                         event: &TextFieldEvent,
                         window: &mut Window,
                         cx: &mut Context<Self>| match event {
            TextFieldEvent::Return => file.go_to_line(id, window, cx),
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            _ => {}
        };
        let going = Going {
            id,
            origin,
            _heard: cx.subscribe_in(&field, window, hear),
            field,
        };
        self.going.insert(0, going);
        cx.notify();
    }

    fn go_to_line(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((going, source)) = self.stop_going(id, window, cx) else {
            return;
        };
        let written = going.field.read(cx).text().to_owned();
        source.update(cx, |source, cx| source.go_to(&going.origin, &written, cx));
    }

    fn stop_going(
        &mut self,
        id: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Going, Entity<Source>)> {
        let at = self.going.iter().position(|going| going.id == id)?;
        let going = self.going.remove(at);
        cx.notify();
        let source = self.searchable()?;
        let focus = source.read(cx).focus().clone();
        focus.focus(window, cx);
        Some((going, source))
    }

    pub(super) fn line_dialogs(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let is_light = cx.theme().scheme == Scheme::Light;
        let rows = self.going.iter();
        let rows = rows.map(|going| self.line_dialog(going, window, cx));
        let all = div().flex_none().w_full().children(rows);
        // One line above all of them.
        let all = all.when(is_light, |all| {
            all.border_t_1().border_color(Color::hex(0xdddddd))
        });
        (!self.going.is_empty()).then_some(all)
    }

    fn line_dialog(&self, going: &Going, window: &Window, cx: &Context<Self>) -> AnyElement {
        let Going { id, field, .. } = going;
        let id = *id;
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
        let go = named_button(names::file_line_go(id), "go")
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
        let go = Control::new(names::file_line_go(id), go, Ring::Around(px(1.)))
            .cursor_default()
            .on_click(Box::new(cx.listener(
                move |file, _: &ClickEvent, window, cx| {
                    file.go_to_line(id, window, cx);
                },
            )));
        let close = named_button(names::file_line_close(id), "close")
            .text_size(px(14.))
            .line_height(px(15.5))
            // It is black in all themes.
            .text_color(black())
            .child("×");
        let close = Control::new(names::file_line_close(id), close, Ring::Around(px(0.)))
            .cursor_default()
            .on_click(Box::new(cx.listener(
                move |file, _: &ClickEvent, window, cx| {
                    file.stop_going(id, window, cx);
                },
            )));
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
            .on_key_down(cx.listener(move |file, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    file.stop_going(id, window, cx);
                }
            }));
        div()
            .named(names::file_line(id))
            .role(Role::Group)
            .relative()
            .flex_none()
            .w_full()
            .pt(px(2.))
            .pr(px(19.))
            .pb(px(4.))
            .pl(px(6.))
            .bg(colors.surface0)
            .text_color(colors.foreground)
            .font_family(self.choices.mono.clone())
            .child(row)
            .child(div().absolute().top(px(3.)).right(px(4.)).child(close))
            .into_any_element()
    }
}

fn named_button(name: Name, label: &'static str) -> Stateful<gpui::Div> {
    div()
        .named(name)
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
}
