//! Fields as they look in a form.

use gpui::prelude::*;
use gpui::{App, Entity, Focusable, MouseButton, Pixels, Stateful, Window, div, px};

use crate::color::Color;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::text_field::TextField;
use crate::theme::{ActiveTheme, radius};

/// How far the ring of the focus goes beyond a field.
pub const RING_EXTENT: Pixels = px(3.);
const RING: Pixels = px(2.);

/// In every theme.
pub const WRONG: Color = Color::hex(0xfc_a5_a5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Usual,
    /// What is in it can't be taken.
    Wrong,
    Disabled,
}

impl State {
    pub const fn disabled(is_disabled: bool) -> Self {
        if is_disabled {
            Self::Disabled
        } else {
            Self::Usual
        }
    }
}

/// Of a field and of everything that stands beside one.
pub(crate) fn height(sizing: Sizing) -> Pixels {
    match sizing {
        Sizing::Pointer => px(32.),
        Sizing::Touch => px(44.),
    }
}

/// Around a frame with this radius whose field has the focus.
pub(crate) fn ring(radius: Pixels, color: Color) -> gpui::Div {
    // It starts at the inside of the frame's own line.
    let beyond = -(RING_EXTENT + px(1.));
    div()
        .absolute()
        .top(beyond)
        .right(beyond)
        .bottom(beyond)
        .left(beyond)
        .rounded(radius + RING_EXTENT)
        .border(RING)
        .border_color(color)
}

/// A field for several lines, in a frame. Its text is as large as `size`.
pub fn lines_field(
    frame: Name,
    field: &Entity<TextField>,
    ground: Color,
    size: Pixels,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    framed(frame, field, State::Usual, window, cx)
        .p_3()
        .bg(ground)
        .text_size(size)
        .line_height((size * 1.4).round())
        .child(field.clone())
}

/// A field for one line, in a frame. Whoever draws it has to do so again when it gets or loses the
/// focus.
pub fn field(
    frame: Name,
    field: &Entity<TextField>,
    state: State,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    framed(frame, field, state, window, cx)
        .min_h(height(sizing))
        .px_3()
        .flex()
        .items_center()
        .bg(theme.colors.surface2)
        .text_size(size)
        .line_height((size * 1.4).round())
        .child(div().flex_1().min_w_0().child(field.clone()))
}

/// The frame with its ring.
fn framed(
    frame: Name,
    field: &Entity<TextField>,
    state: State,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    let is_disabled = state == State::Disabled;
    let wrong = (state == State::Wrong).then_some(WRONG);
    let is_focused = field.focus_handle(cx).is_focused(window) && !is_disabled;
    let ring = is_focused.then(|| ring(radius::LG, wrong.unwrap_or(theme.colors.accent)));
    let border = wrong.unwrap_or(theme.colors.border_accent);
    let own = field.clone();
    div()
        .named(frame)
        .relative()
        .rounded(radius::LG)
        .border_1()
        .border_color(wrong.unwrap_or(if is_focused {
            theme.colors.border_focus
        } else {
            Color::TRANSPARENT
        }))
        .text_color(theme.colors.foreground)
        .when(is_disabled, |frame| frame.opacity(0.5))
        .when(!is_disabled, |frame| {
            frame
                .when(!is_focused, |frame| {
                    frame.hover(move |style| style.border_color(border))
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    // The field itself puts the caret where the mouse is.
                    if !own.focus_handle(cx).is_focused(window) {
                        own.focus_handle(cx).focus(window, cx);
                    }
                })
        })
        .children(ring)
}
