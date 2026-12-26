//! Fields as they look in a form.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Entity, Focusable, MouseButton, Pixels, Role, SharedString, Stateful, Window,
    div, px,
};

use crate::card::{line, text_name};
use crate::color::Color;
use crate::control::{Control, Press, Ring};
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::text_field::{Kind, TextField};
use crate::theme::{ActiveTheme, icon, radius};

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
pub fn height(sizing: Sizing) -> Pixels {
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

/// A field for one line, in a frame. Whoever draws it has to do so again when it gets or loses the
/// focus.
pub fn field(
    name: Name,
    field: &Entity<TextField>,
    state: State,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let text = div().flex_1().min_w_0().child(field.clone());
    frame(name, field, state, sizing, window, cx).child(text)
}

/// Like [`field`], but lower under a mouse and with smaller text.
pub fn small_field(
    name: Name,
    field: &Entity<TextField>,
    state: State,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let full = self::field(name, field, state, sizing, window, cx);
    let size = cx.theme().font_sizes.sm;
    match sizing {
        Sizing::Pointer => full
            .min_h(px(28.))
            .px_2()
            .text_size(size)
            .line_height((size * 1.4).round()),
        Sizing::Touch => full,
    }
}

/// Like [`field`], with a small picture before the text.
pub fn field_with_icon(
    name: Name,
    drawing: Icon,
    field: &Entity<TextField>,
    state: State,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let drawing = drawing.draw(icon::MD, sizing).flex_none();
    let text = div().flex_1().min_w_0().child(field.clone());
    frame(name, field, state, sizing, window, cx)
        .gap_2()
        .child(drawing.text_color(cx.theme().colors.foreground_muted))
        .child(text)
}

/// Like [`field`], for several lines.
pub fn area(
    name: Name,
    field: &Entity<TextField>,
    state: State,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let text = div().flex_1().min_w_0().child(field.clone());
    let frame = frame(name, field, state, sizing, window, cx);
    frame.items_start().py_3().child(text)
}

/// Like [`area`], with room of the same width on all sides, another ground and text as large as `size`.
pub fn lines_field(
    name: Name,
    field: &Entity<TextField>,
    ground: Color,
    size: Pixels,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    framed(name, field, State::Usual, window, cx)
        .p_3()
        .bg(ground)
        .text_size(size)
        .line_height((size * 1.4).round())
        .child(field.clone())
}

/// What an [`area`] of this many lines is made with. In a browser and on a desktop, longer text
/// scrolls. On a phone, the field grows.
pub fn lines_of(count: usize, cx: &App) -> Kind {
    let least = line_of_text(cx) * count as f32;
    let most = if cfg!(target_os = "ios") {
        px(f32::MAX)
    } else {
        least
    };
    Kind::Lines { least, most }
}

fn line_of_text(cx: &App) -> Pixels {
    (cx.theme().font_sizes.base * 1.4).round()
}

/// A field for several lines that fills a card, which is its frame. While it has the focus, its
/// ground is another one.
pub fn area_in_card(
    name: Name,
    field: &Entity<TextField>,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    let is_focused = field.focus_handle(cx).is_focused(window);
    let own = field.clone();
    div()
        .named(name)
        .px_4()
        .py_3()
        .rounded(radius::LG)
        .when(is_focused, |frame| frame.bg(theme.colors.surface2))
        .text_size(theme.font_sizes.base)
        .line_height(line_of_text(cx))
        .text_color(theme.colors.foreground)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !own.focus_handle(cx).is_focused(window) {
                own.focus_handle(cx).focus(window, cx);
            }
        })
        .child(field.clone())
}

/// More about a field, below it, while nothing is wrong with it.
pub fn hint(name: Name, text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let text = div()
        .named(name)
        .text_size(size)
        .line_height((size * 1.4).round())
        .text_color(theme.colors.foreground_muted)
        .child(text.into());
    div().child(text)
}

/// A field under what it is for, and what is wrong with it.
pub fn labeled(
    label: impl Into<SharedString>,
    field: impl IntoElement,
    problem: Option<(Name, SharedString)>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    labeled_with(label, None, field, problem, window, cx)
}

/// Like [`labeled`], with something at the other end of the line above the field.
pub fn labeled_with(
    label: impl Into<SharedString>,
    beside: Option<AnyElement>,
    field: impl IntoElement,
    problem: Option<(Name, SharedString)>,
    window: &Window,
    cx: &App,
) -> gpui::Div {
    let label = label.into();
    let theme = cx.theme();
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let problem = problem.map(|(name, problem)| {
        div()
            .named(name)
            .text_size(small)
            .line_height((small * 1.4).round())
            .text_color(WRONG)
            .child(problem)
    });
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .named(text_name(&label))
                        .text_size(base)
                        .line_height(line(base, window))
                        .text_color(theme.colors.foreground_muted)
                        .child(label),
                )
                .children(beside),
        )
        .child(field)
        .children(problem)
}

/// What a [`select`] shows.
pub struct Chosen {
    pub leading: Option<AnyElement>,
    pub text: SharedString,
    /// Nothing is chosen, and the text asks for it.
    pub is_placeholder: bool,
}

/// The frame of a field that opens something to choose from. `spoken` is what a screen reader calls
/// it.
pub fn select(
    name: Name,
    spoken: impl Into<SharedString>,
    chosen: Chosen,
    is_open: bool,
    is_disabled: bool,
    sizing: Sizing,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let muted = theme.colors.foreground_muted;
    let text = div().flex_1().min_w_0().truncate();
    let text = text.text_color(if chosen.is_placeholder {
        muted
    } else {
        theme.colors.foreground
    });
    let arrow = Icon::ChevronDown.draw(icon::MD, sizing).flex_none();
    let button = framed_button(name.clone(), spoken, is_open, is_disabled, sizing, cx)
        .w_full()
        .px_3()
        .gap_2()
        .children(chosen.leading)
        .child(text.child(chosen.text))
        .child(arrow.text_color(muted));
    Control::new(name, button, Ring::Around(radius::LG)).disabled(is_disabled)
}

/// A button that stands among fields and looks like them.
pub fn framed_button(
    name: Name,
    spoken: impl Into<SharedString>,
    is_open: bool,
    is_disabled: bool,
    sizing: Sizing,
    cx: &App,
) -> Stateful<gpui::Div> {
    let colors = &cx.theme().colors;
    let (hovered, active) = (colors.border_accent, colors.border_focus);
    let ring = is_open.then(|| ring(radius::LG, colors.accent));
    div()
        .named(name)
        .role(Role::Button)
        .aria_label(spoken)
        .relative()
        .min_h(height(sizing))
        .flex()
        .items_center()
        .rounded(radius::LG)
        .border_1()
        .border_color(if is_open { active } else { Color::TRANSPARENT })
        .bg(colors.surface2)
        .text_size(cx.theme().font_sizes.base)
        .line_height(line_of_text(cx))
        .when(!is_open && !is_disabled, |button| {
            button
                .hover(move |style| style.border_color(hovered))
                .active(move |style| style.border_color(active))
        })
        .children(ring)
}

/// The search at the end of a sheet. It is like the cards above it. `is_narrow` is for a window as
/// narrow as a phone.
pub fn search(
    names: (Name, Name),
    field: &Entity<TextField>,
    clear: Press,
    is_narrow: bool,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    // Its glyph stands below those of the cards.
    with_glyph(icon::MD, names, field, clear, sizing, window, cx)
        .h(px(46.))
        .when(is_narrow, Styled::px_4)
}

/// The search above a list, as high as the other fields.
pub fn filter(
    names: (Name, Name),
    field: &Entity<TextField>,
    clear: Press,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    with_glyph(icon::SM, names, field, clear, sizing, window, cx)
}

fn with_glyph(
    place: Pixels,
    (frame_name, clear_name): (Name, Name),
    field: &Entity<TextField>,
    clear: Press,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    let glyph = |drawing: Icon| {
        let drawing = drawing.draw(icon::SM, sizing);
        drawing.text_color(theme.colors.foreground_muted)
    };
    let slot = div().flex_none().w(place).flex().justify_center();
    let text = div().flex_1().min_w_0().child(field.clone());
    let clear = (!field.read(cx).text().is_empty()).then(|| {
        let (size, hang) = match sizing {
            Sizing::Touch => (px(44.), px(12.)),
            Sizing::Pointer => (px(24.), px(4.)),
        };
        let over = theme.colors.interaction_highlight;
        let button = div()
            .named(clear_name.clone())
            .role(Role::Button)
            .aria_label("Clear search")
            .flex_none()
            .size(size)
            .mr(-hang)
            .rounded(radius::MD)
            .flex()
            .items_center()
            .justify_center()
            .hover(move |style| style.bg(over))
            .active(move |style| style.bg(over))
            .child(glyph(Icon::X));
        Control::new(clear_name, button, Ring::Inside(radius::MD)).on_click(clear)
    });
    frame(frame_name, field, State::Usual, sizing, window, cx)
        .w_full()
        .gap_2()
        .child(slot.child(glyph(Icon::Search)))
        .child(text)
        .children(clear)
}

fn frame(
    name: Name,
    field: &Entity<TextField>,
    state: State,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<gpui::Div> {
    let theme = cx.theme();
    framed(name, field, state, window, cx)
        .min_h(height(sizing))
        .px_3()
        .flex()
        .items_center()
        .bg(theme.colors.surface2)
        .text_size(theme.font_sizes.base)
        .line_height(line_of_text(cx))
}

/// The line around a field, with its ring.
fn framed(
    name: Name,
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
        .named(name)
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
