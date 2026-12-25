//! A small switch between views of the same thing.

use gpui::prelude::*;
use gpui::{App, BoxShadow, Div, Pixels, Role, Stateful, Window, div, point, px};

use crate::control::{Control, Press, Ring};
use crate::font::line_height;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::pointer::sizing;
use crate::theme::{ActiveTheme, radius};
use crate::tight::tight;

const INSET: Pixels = px(2.);

/// One of the views.
pub struct Choice {
    pub name: Name,
    pub label: &'static str,
    pub is_selected: bool,
    /// Only for one that is not selected yet.
    pub on_choose: Press,
}

pub fn switch(
    name: Name,
    choices: impl IntoIterator<Item = Choice>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let choices = choices.into_iter().map(|choice| part(choice, window, cx));
    let height = match sizing(window, cx) {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    };
    div()
        .named(name)
        .flex_none()
        .h(height)
        .p(INSET)
        .flex()
        .gap(INSET)
        .rounded(radius::FULL)
        .bg(cx.theme().colors.surface2)
        .children(choices)
}

fn part(choice: Choice, window: &Window, cx: &App) -> Control {
    let theme = cx.theme();
    let colors = &theme.colors;
    let (hovered, pressed) = (colors.interaction_highlight, colors.surface3);
    let size = theme.font_sizes.sm;
    let shadow = theme.shadows.sm;
    let button = div()
        .named(choice.name.clone())
        .role(Role::Button)
        .aria_label(choice.label)
        .aria_selected(choice.is_selected)
        .h_full()
        .px_2()
        .flex()
        .items_center()
        .rounded(radius::FULL)
        .border_1()
        .text_size(size)
        .line_height(line_height(size, window))
        .map(|button| {
            if choice.is_selected {
                button
                    .text_color(colors.foreground)
                    .bg(colors.surface_segment_thumb)
                    .border_color(colors.border_segment_thumb)
                    .shadow(vec![BoxShadow {
                        color: shadow.color.into(),
                        offset: point(px(0.), px(1.)),
                        // GPUI's is how far half of it reaches.
                        blur_radius: px(1.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
            } else {
                button
                    .text_color(colors.foreground_muted)
                    .border_color(gpui::transparent_black())
                    .hover(move |style| style.bg(hovered))
                    .active(move |style| style.bg(pressed))
            }
        })
        .child(tight(choice.label));
    let control = Control::new(choice.name, button, Ring::Around(radius::FULL));
    if choice.is_selected {
        control
    } else {
        control.on_click(choice.on_choose)
    }
}
