//! A row of choices of which one is taken.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, SharedString, Stateful, Window, div, point, px};

use crate::control::{Control, Press, Ring, Tooltip};
use crate::font::lines;
use crate::form;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, icon, radius};
use crate::tight::tight;

const INSET: Pixels = px(2.);

/// One of the choices.
pub struct Segment {
    pub name: Name,
    pub label: SharedString,
    pub icon: Option<Icon>,
    pub is_selected: bool,
    /// It can't be taken now, and a mouse that rests on it learns why.
    pub why_not: Option<Tooltip>,
    /// What a mouse that rests on one that can be taken learns.
    pub tooltip: Option<Tooltip>,
    /// It can't be taken now, for a reason that all of them share.
    pub is_disabled: bool,
    /// Only for one that is not selected yet.
    pub on_choose: Press,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Size {
    Usual,
    Small,
}

impl Size {
    fn height(self, sizing: Sizing) -> Pixels {
        match (self, sizing) {
            (Self::Usual, _) => form::height(sizing),
            (Self::Small, Sizing::Pointer) => px(28.),
            (Self::Small, Sizing::Touch) => px(32.),
        }
    }
}

/// A choice with only a label.
pub struct Pill {
    pub name: Name,
    pub label: &'static str,
    pub is_selected: bool,
    pub on_choose: Press,
}

/// Choices without a track around them, each as wide as its label.
pub fn pills(
    choices: impl IntoIterator<Item = Pill>,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let height = match sizing {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    };
    let choices = choices.into_iter();
    div()
        .h(height)
        .flex()
        .items_center()
        .gap_1()
        .children(choices.map(|choice| pill(choice, height - INSET * 2., window, cx)))
}

/// Like [`pills`] on a touch screen, but a finger can also press above and below each of them.
pub fn pills_in_line(choices: impl IntoIterator<Item = Pill>, window: &Window, cx: &App) -> Div {
    let line = px(Sizing::Touch.bar());
    let pressed = cx.theme().colors.surface3;
    let pill = |choice: Pill| {
        let group = SharedString::from(choice.name.as_str().to_owned());
        let drawing = drawn(&choice, px(28.), window, cx).id("pill");
        let drawing = match choice.is_selected {
            true => drawing,
            false => drawing.group_active(group.clone(), move |pill| pill.bg(pressed)),
        };
        let button = named(&choice, div().group(group))
            .h(line)
            .flex_none()
            .flex()
            .items_center()
            .child(drawing);
        Control::new(choice.name, button, Ring::Missing).on_click(choice.on_choose)
    };
    let choices = choices.into_iter();
    div()
        .h(line)
        .flex()
        .items_center()
        .gap_1()
        .children(choices.map(pill))
}

fn pill(choice: Pill, height: Pixels, window: &Window, cx: &App) -> Control {
    let colors = &cx.theme().colors;
    let (hovered, pressed) = (colors.interaction_highlight, colors.surface3);
    let button = named(&choice, drawn(&choice, height, window, cx));
    let button = match choice.is_selected {
        true => button,
        false => button
            .hover(move |pill| pill.bg(hovered))
            .active(move |pill| pill.bg(pressed)),
    };
    Control::new(choice.name, button, Ring::Around(radius::FULL)).on_click(choice.on_choose)
}

fn named(choice: &Pill, button: Div) -> Stateful<Div> {
    button
        .named(choice.name.clone())
        .role(Role::Button)
        .aria_label(choice.label)
        .aria_selected(choice.is_selected)
}

fn drawn(choice: &Pill, height: Pixels, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let colors = &theme.colors;
    let pill = div()
        .h(height)
        .flex_none()
        // With the border, which nobody sees.
        .px(px(9.))
        .flex()
        .items_center()
        .rounded(radius::FULL)
        .text_size(theme.font_sizes.sm)
        .line_height(lines(window).1);
    let pill = match choice.is_selected {
        true => pill.bg(colors.surface3).text_color(colors.foreground),
        false => pill.text_color(colors.foreground_muted),
    };
    pill.child(tight(choice.label))
}

/// They share the width equally.
pub fn segments(
    name: Name,
    choices: impl IntoIterator<Item = Segment>,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let equal = |choice: Control| choice.flex_1().min_w_0();
    row(name, choices, equal, Size::Usual, sizing, window, cx)
}

/// Each is as wide as what it says.
pub fn close_segments(
    name: Name,
    choices: impl IntoIterator<Item = Segment>,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let own = |choice: Control| choice.flex_none();
    row(name, choices, own, Size::Usual, sizing, window, cx)
}

/// As [`close_segments`], for a row with other small things.
pub fn small_segments(
    name: Name,
    choices: impl IntoIterator<Item = Segment>,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let own = |choice: Control| choice.flex_none();
    row(name, choices, own, Size::Small, sizing, window, cx)
}

fn row(
    name: Name,
    choices: impl IntoIterator<Item = Segment>,
    fit: impl Fn(Control) -> Control,
    size: Size,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let row = div()
        .named(name)
        .h(size.height(sizing))
        .p(INSET)
        .flex()
        .gap(INSET)
        .rounded(radius::FULL)
        .bg(cx.theme().colors.surface2);
    row.children(
        choices
            .into_iter()
            .map(|choice| fit(segment(choice, size, sizing, window, cx))),
    )
}

fn segment(choice: Segment, own: Size, sizing: Sizing, window: &Window, cx: &App) -> Control {
    let theme = cx.theme();
    let colors = &theme.colors;
    let Segment {
        name,
        label,
        icon,
        is_selected,
        why_not,
        tooltip,
        is_disabled,
        on_choose,
    } = choice;
    let is_disabled = is_disabled || why_not.is_some();
    let color = if is_selected {
        colors.foreground
    } else {
        colors.foreground_muted
    };
    let (hovered, pressed) = (colors.interaction_highlight, colors.surface3);
    let ((line, small_line), sizes) = (lines(window), &theme.font_sizes);
    let (size, line, beside) = match own {
        Size::Usual => (sizes.base, line, px(12.)),
        Size::Small => (sizes.sm, small_line, px(8.)),
    };
    let shadow = theme.shadows.sm;
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label.clone())
        .aria_selected(is_selected)
        .h_full()
        .px(beside)
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .rounded(radius::FULL)
        .border_1()
        .text_size(size)
        .line_height(line)
        .text_color(color)
        .map(|button| {
            if is_selected {
                button
                    .bg(colors.surface_segment_thumb)
                    .border_color(colors.border_segment_thumb)
                    .shadow(vec![gpui::BoxShadow {
                        color: shadow.color.into(),
                        offset: point(px(0.), px(1.)),
                        // GPUI's is how far half of it reaches.
                        blur_radius: px(1.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
            } else if is_disabled {
                button.border_color(gpui::transparent_black())
            } else {
                button
                    .border_color(gpui::transparent_black())
                    .hover(move |style| style.bg(hovered))
                    .active(move |style| style.bg(pressed))
            }
        })
        .children(icon.map(|icon| icon.draw(icon::SM, sizing).text_color(color)))
        .child(div().min_w_0().truncate().child(label));
    let control = Control::new(name, button, Ring::Around(radius::FULL)).disabled(is_disabled);
    let control = match why_not.or(tooltip) {
        Some(tooltip) => control.tooltip(tooltip),
        None => control,
    };
    if is_selected {
        control
    } else {
        control.on_click(on_choose)
    }
}
