//! Something that is on or off.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, App, BoxShadow, Pixels, Role, SharedString, Toggled, Window, div,
    ease_in_out, point, px,
};

use crate::color::Color;
use crate::control::{Control, Press, Ring};
use crate::form;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, radius};

const TURNING: Duration = Duration::from_millis(180);
const AROUND_THUMB: f32 = 2.;

/// The shadow of something round that is moved along a track.
pub(crate) fn below_thumb() -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: Color::hex(0).alpha(0.25).into(),
        offset: point(px(0.), px(1.)),
        // GPUI's is how far half of it reaches.
        blur_radius: px(1.),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// `label` is what a screen reader calls it. A press asks for the other state. Without
/// `turn` it is pale and stays as it is.
pub fn switch(
    name: Name,
    label: impl Into<SharedString>,
    is_on: bool,
    turn: Option<Press>,
    sizing: Sizing,
    window: &mut Window,
    cx: &mut App,
) -> Control {
    draw(
        (name, label.into()),
        (is_on, turn),
        (sizing, form::height(sizing)),
        window,
        cx,
    )
}

/// A [`switch`] for a [`nested_row`](crate::card::nested_row). It is as small on a phone.
pub fn small_switch(
    name: Name,
    label: impl Into<SharedString>,
    is_on: bool,
    turn: Option<Press>,
    sizing: Sizing,
    window: &mut Window,
    cx: &mut App,
) -> Control {
    let pressed = match sizing {
        Sizing::Pointer => px(28.),
        Sizing::Touch => px(32.),
    };
    let size = (Sizing::Pointer, pressed);
    draw((name, label.into()), (is_on, turn), size, window, cx)
}

/// `pressed` is how high it takes presses.
fn draw(
    (name, label): (Name, SharedString),
    (is_on, turn): (bool, Option<Press>),
    (sizing, pressed): (Sizing, Pixels),
    window: &mut Window,
    cx: &mut App,
) -> Control {
    let (width, height) = match sizing {
        Sizing::Pointer => (34., 20.),
        Sizing::Touch => (44., 26.),
    };
    let thumb = height - 2. * AROUND_THUMB;
    let most = width - height;
    // Only a change is shown as a movement, not the first look at it.
    let seen = window.use_keyed_state(name.shared(), cx, |_, _| (is_on, 0_usize));
    if seen.read(cx).0 != is_on {
        seen.update(cx, |(was_on, turns), _| {
            *was_on = is_on;
            *turns += 1;
        });
    }
    let turns = seen.read(cx).1;

    let colors = &cx.theme().colors;
    let (off, on) = (colors.surface3, colors.accent);
    let (thumb_off, thumb_on) = (Color::WHITE, colors.accent_foreground);
    let draw = move |part: f32| {
        let thumb = div()
            .size(px(thumb))
            .ml(px(part * most))
            .rounded(radius::FULL)
            .bg(thumb_off.mix(thumb_on, part))
            .shadow(below_thumb());
        div()
            .w(px(width))
            .h(px(height))
            .p(px(AROUND_THUMB))
            .rounded(radius::FULL)
            .bg(off.mix(on, part))
            .child(thumb)
    };
    let track = if turns == 0 {
        draw(if is_on { 1. } else { 0. }).into_any_element()
    } else {
        let animation = Animation::new(TURNING).with_easing(ease_in_out);
        let id = Name::of(name.as_str(), turns).shared();
        div()
            .with_animation(id, animation, move |around, part| {
                around.child(draw(if is_on { part } else { 1. - part }))
            })
            .into_any_element()
    };
    // It takes presses as high as every other control, and the row around it does not see that.
    let taller = (f32::from(pressed) - height) / 2.;
    let button = div()
        .named(name.clone())
        .role(Role::Switch)
        .aria_label(label)
        .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
        .h(pressed)
        .my(px(-taller))
        .flex()
        .items_center()
        .child(track);
    let control = Control::new(name, button, Ring::Around(radius::FULL));
    match turn {
        Some(turn) => control.on_click(turn),
        None => control.disabled(true),
    }
}
