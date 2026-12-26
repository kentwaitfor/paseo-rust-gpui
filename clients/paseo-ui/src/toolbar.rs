//! The bar over what a panel shows.

use gpui::prelude::*;
use gpui::{AnyElement, Div, MouseButton, Pixels, Role, SharedString, Stateful, Window, div, px};

use crate::button::{Place, icon_button};
use crate::control::{Control, Ring, Tooltip};
use crate::floating::Side;
use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::spinner_of;
use crate::names::{Name, Named};
use crate::theme::{Theme, icon, radius};
use crate::tight::tight;

/// From the edge of the panel to what can be seen at its end.
const RAIL: Pixels = px(8.);

/// What a bar ends with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// An icon in a button that can't be seen. The button is nearer to the edge.
    Icon,
    /// Something with a line around it.
    Frame,
}

pub fn toolbar(name: Name, end: End, sizing: Sizing, theme: &Theme) -> Stateful<Div> {
    let hidden = match end {
        End::Icon => (Place::Block.size(sizing) - Place::Block.glyph(sizing)) / 2.,
        End::Frame => px(0.),
    };
    div()
        .named(name)
        .flex_none()
        .h(match sizing {
            Sizing::Pointer => px(36.),
            Sizing::Touch => px(44.),
        })
        .flex()
        .items_center()
        .gap_2()
        .pl_2()
        // A large button would reach over the edge.
        .pr((RAIL - hidden).max(px(0.)))
        .bg(theme.colors.surface0)
        .border_b_1()
        .border_color(theme.colors.border)
}

/// What a bar says about its panel, at its start.
pub fn lead() -> Div {
    div().flex_1().min_w_0().flex().items_center().gap_1()
}

/// The buttons at the end of a bar.
pub fn controls() -> Div {
    div().flex_none().flex().items_center().gap(px(1.))
}

pub fn toolbar_button(
    (name, label): (Name, impl Into<SharedString>),
    icon: Icon,
    sizing: Sizing,
    theme: &Theme,
) -> Control {
    toolbar_button_in(Place::Block, (name, label), icon, sizing, theme)
}

/// Like [`toolbar_button`], where the icon has another size.
pub fn toolbar_button_in(
    place: Place,
    (name, label): (Name, impl Into<SharedString>),
    icon: Icon,
    sizing: Sizing,
    theme: &Theme,
) -> Control {
    let label = label.into();
    let color = theme.colors.foreground_extra_muted;
    icon_button((name, label.clone()), icon, color, place, sizing, theme)
        .tooltip(Tooltip::new(label, Side::Bottom).small())
}

/// Like [`toolbar_button`], for one that opens a menu. No tooltip says its name, as in the original:
/// there it waits for a place that such a button never tells.
pub fn menu_button(
    (name, label): (Name, impl Into<SharedString>),
    icon: Icon,
    is_open: bool,
    sizing: Sizing,
    theme: &Theme,
) -> Control {
    let color = theme.colors.foreground_extra_muted;
    icon_button((name, label), icon, color, Place::Block, sizing, theme).highlighted(is_open, theme)
}

/// In place of a button that is at work, and does nothing else meanwhile.
pub fn busy(name: Name, place: Place, sizing: Sizing, theme: &Theme) -> Div {
    let color = theme.colors.foreground_extra_muted;
    div()
        .size(place.size(sizing))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .opacity(0.5)
        .child(spinner_of(name, place.glyph(sizing), color))
}

/// A text that opens a menu, such as the name of what is chosen.
pub fn label_button(
    named: (Name, impl Into<SharedString>),
    text: impl Into<SharedString>,
    is_open: bool,
    sizing: Sizing,
    window: &Window,
    theme: &Theme,
) -> Control {
    let arrow = Icon::ChevronDown
        .draw(icon::XS, sizing)
        .text_color(theme.colors.foreground_extra_muted);
    let parts = |words: Stateful<Div>| [words.into_any_element(), arrow.into_any_element()];
    words_button(named, text, is_open, parts, window, theme)
}

/// A text behind an icon, that goes somewhere.
pub fn link_button(
    named: (Name, impl Into<SharedString>),
    icon: impl IntoElement,
    text: impl Into<SharedString>,
    window: &Window,
    theme: &Theme,
) -> Control {
    let parts = |words: Stateful<Div>| [icon.into_any_element(), words.into_any_element()];
    words_button(named, text, false, parts, window, theme)
}

fn words_button(
    (name, label): (Name, impl Into<SharedString>),
    text: impl Into<SharedString>,
    is_open: bool,
    parts: impl FnOnce(Stateful<Div>) -> [AnyElement; 2],
    window: &Window,
    theme: &Theme,
) -> Control {
    let size = theme.font_sizes.sm;
    let (highlight, bright) = (theme.colors.interaction_highlight, theme.colors.foreground);
    let group = name.as_str().to_owned();
    let words = div()
        // Without an ID, GPUI does not color its letters under a mouse.
        .id("words")
        .min_w_0()
        .flex()
        .text_size(size)
        .line_height(line_height(size, window))
        .text_color(if is_open {
            bright
        } else {
            theme.colors.foreground_muted
        })
        .group_hover(group.clone(), move |words| words.text_color(bright))
        .child(tight(text).shortens());
    let button = div()
        .group(group)
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label.into())
        .min_w_0()
        .flex()
        .items_center()
        .gap_1()
        .p_1()
        .rounded(radius::MD)
        .hover(move |button| button.bg(highlight))
        .active(move |button| button.bg(highlight))
        .when(is_open, |button| button.bg(highlight))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .children(parts(words));
    Control::new(name, button, Ring::Around(radius::MD))
}
