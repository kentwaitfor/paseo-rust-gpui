//! A row of choices of which one is taken.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, Stateful, Window, div, point, px};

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
    pub label: &'static str,
    pub icon: Icon,
    pub is_selected: bool,
    /// It can't be taken now, and a mouse that rests on it learns why.
    pub why_not: Option<Tooltip>,
    /// Only for one that is not selected yet.
    pub on_choose: Press,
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

fn pill(choice: Pill, height: Pixels, window: &Window, cx: &App) -> Control {
    let theme = cx.theme();
    let colors = &theme.colors;
    let (hovered, pressed) = (colors.interaction_highlight, colors.surface3);
    let button = div()
        .named(choice.name.clone())
        .role(Role::Button)
        .aria_label(choice.label)
        .aria_selected(choice.is_selected)
        .h(height)
        .flex_none()
        // With the border, which nobody sees.
        .px(px(9.))
        .flex()
        .items_center()
        .rounded(radius::FULL)
        .text_size(theme.font_sizes.sm)
        .line_height(lines(window).1)
        .map(|button| match choice.is_selected {
            true => button.bg(pressed).text_color(colors.foreground),
            false => button
                .text_color(colors.foreground_muted)
                .hover(move |style| style.bg(hovered))
                .active(move |style| style.bg(pressed)),
        })
        .child(tight(choice.label));
    Control::new(choice.name, button, Ring::Around(radius::FULL)).on_click(choice.on_choose)
}

/// They share the width equally.
pub fn segments(
    name: Name,
    choices: impl IntoIterator<Item = Segment>,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let row = div()
        .named(name)
        .h(form::height(sizing))
        .p(INSET)
        .flex()
        .gap(INSET)
        .rounded(radius::FULL)
        .bg(cx.theme().colors.surface2);
    row.children(
        choices
            .into_iter()
            .map(|choice| segment(choice, sizing, window, cx)),
    )
}

fn segment(choice: Segment, sizing: Sizing, window: &Window, cx: &App) -> Control {
    let theme = cx.theme();
    let colors = &theme.colors;
    let Segment {
        name,
        label,
        icon,
        is_selected,
        why_not,
        on_choose,
    } = choice;
    let is_disabled = why_not.is_some();
    let color = if is_selected {
        colors.foreground
    } else {
        colors.foreground_muted
    };
    let (hovered, pressed) = (colors.interaction_highlight, colors.surface3);
    let size = theme.font_sizes.base;
    let shadow = theme.shadows.sm;
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(is_selected)
        .flex_1()
        .min_w_0()
        .h_full()
        .px_3()
        .flex()
        .items_center()
        .justify_center()
        .gap_1()
        .rounded(radius::FULL)
        .border_1()
        .text_size(size)
        .line_height(lines(window).0)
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
        .child(icon.draw(icon::SM, sizing).text_color(color))
        .child(div().min_w_0().truncate().child(label));
    let control = Control::new(name, button, Ring::Around(radius::FULL)).disabled(is_disabled);
    let control = match why_not {
        Some(why) => control.tooltip(why),
        None => control,
    };
    if is_selected {
        control
    } else {
        control.on_click(on_choose)
    }
}
