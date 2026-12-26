//! The small field above a list, to look for something in it.

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, Focusable, MouseButton, Pixels, Role, SharedString,
    Subscription, Window, div, px,
};

use crate::color::Color;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::pointer::sizing;
use crate::text_field::{Kind, TextField, TextFieldEvent};
use crate::theme::{ActiveTheme, icon, radius};

/// The text is another one now.
pub struct Changed;

pub struct SearchField {
    name: Name,
    clear: (Name, SharedString),
    field: Entity<TextField>,
    _field: Subscription,
}

impl EventEmitter<Changed> for SearchField {}

/// From the edge of the field to the outside of the ring around it.
const RING: Pixels = px(3.);

impl SearchField {
    /// `label` is also what it says while it is empty. `clear` is the button that empties it.
    pub fn new(
        name: Name,
        label: impl Into<SharedString>,
        clear: (Name, &'static str),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let label = label.into();
        let own = cx.weak_entity();
        let field = cx.new(|cx| {
            let mut field = TextField::new(name.clone(), label.clone(), Kind::Line, window, cx)
                .clear_placeholder()
                .on_key(move |key, window, cx| {
                    if key.key == "escape" {
                        own.update(cx, |own, cx| own.empty(window, cx)).ok();
                    }
                    false
                });
            field.set_placeholder(label, cx);
            field
        });
        let hear = |_: &mut Self, _, event: &TextFieldEvent, cx: &mut Context<Self>| match event {
            TextFieldEvent::Changed => {
                cx.emit(Changed);
                cx.notify();
            }
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            TextFieldEvent::Moved | TextFieldEvent::Return | TextFieldEvent::Pasted(_) => {}
        };
        Self {
            name,
            clear: (clear.0, clear.1.into()),
            _field: cx.subscribe(&field, hear),
            field,
        }
    }

    pub fn text<'a>(&self, cx: &'a gpui::App) -> &'a str {
        self.field.read(cx).text()
    }

    /// This is told as well.
    pub fn empty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.text(cx).is_empty() {
            self.field
                .update(cx, |field, cx| field.set_text("", window, cx));
            cx.emit(Changed);
            cx.notify();
        }
    }
}

impl Render for SearchField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let sizing = sizing(window, cx);
        let (height, button, beyond) = match sizing {
            Sizing::Pointer => (px(28.), px(20.), px(-2.)),
            Sizing::Touch => (px(32.), px(32.), px(-8.)),
        };
        let size = theme.font_sizes.sm;
        let muted = theme.colors.foreground_muted;
        let is_focused = self.field.focus_handle(cx).is_focused(window);
        let ring = is_focused.then(|| {
            // It is placed from inside of the frame's own line.
            let beyond = -(RING + px(1.));
            div()
                .absolute()
                .top(beyond)
                .right(beyond)
                .bottom(beyond)
                .left(beyond)
                .rounded(radius::MD + RING)
                .border_2()
                .border_color(theme.colors.accent)
        });
        let highlight = theme.colors.interaction_highlight;
        let clear = (!self.text(cx).is_empty()).then(|| {
            let (name, label) = self.clear.clone();
            div()
                .named(name)
                .role(Role::Button)
                .aria_label(label)
                .size(button)
                .mr(beyond)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(radius::MD)
                .cursor_pointer()
                .hover(move |button| button.bg(highlight))
                .active(move |button| button.bg(highlight))
                .on_click(cx.listener(|own, _, window, cx| own.empty(window, cx)))
                .child(Icon::X.draw(icon::XS, sizing).text_color(muted))
        });
        let border = theme.colors.border_accent;
        let field = self.field.clone();
        div()
            .named(Name::of(self.name.as_str(), "container"))
            .relative()
            .w_full()
            .h(height)
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded(radius::MD)
            .border_1()
            .border_color(if is_focused {
                theme.colors.border_focus
            } else {
                Color::TRANSPARENT
            })
            .when(!is_focused, |frame| {
                frame.hover(move |frame| frame.border_color(border))
            })
            .bg(theme.colors.surface2)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                // The field itself puts the caret where the mouse is.
                if !field.focus_handle(cx).is_focused(window) {
                    field.focus_handle(cx).focus(window, cx);
                }
            })
            .children(ring)
            .child(Icon::Search.draw(icon::SM, sizing).text_color(muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(size)
                    .line_height((size * 1.4).round())
                    .text_color(theme.colors.foreground)
                    .child(self.field.clone()),
            )
            .children(clear)
    }
}
