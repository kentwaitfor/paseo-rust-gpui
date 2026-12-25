//! What shows while the app starts.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt, Div, IntoElement, Role, div, px, svg};

use crate::color::Color;
use crate::grab::moves_window;
use crate::names::{Named, STARTUP_SPLASH};
use crate::theme::Theme;

/// The logo as Paseo draws it everywhere else.
pub(crate) const MARK: &[u8] = include_bytes!("../assets/paseo.svg");

/// Paseo's web page and desktop app start with an older drawing of the logo than its phone app.
const LOGO: &[u8] = if cfg!(target_os = "ios") {
    MARK
} else {
    include_bytes!("../assets/startup.svg")
};

const PHONE_APP: bool = cfg!(target_os = "ios");
const SIZE: f32 = if PHONE_APP { 182. } else { 96. };
/// On a phone it takes over from the launch screen, whose logo is centered by eye.
const NUDGE: f32 = if PHONE_APP { -4. } else { 0. };

const ROUND: Duration = Duration::from_millis(1800);
/// The width of the light, and how far it starts and ends beside the logo.
const LIGHT: f32 = 120.;
/// GPUI draws a picture in one color, so the logo is cut into strips this wide.
const STRIP: f32 = 1.;

/// How the logo looks somewhere.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shade {
    /// How much of the logo's own color there is.
    opacity: f32,
    /// How much white lies over it.
    white: f32,
}

/// The shade at `x`, when `part` of a round is over.
fn shade(phone_app: bool, x: f32, size: f32, part: f32) -> Shade {
    if phone_app {
        let from = -LIGHT + part * (size + 2. * LIGHT);
        let to_middle = ((x - from) / LIGHT - 0.5).abs() * 2.;
        return Shade {
            opacity: 1.,
            white: 0.4 * (1. - to_middle).max(0.),
        };
    }
    // Here the light is a bright line between two dim ones, in a pattern that repeats.
    let (beyond, pattern) = (size + LIGHT, size + 2. * LIGHT);
    let from = -beyond + part * 2. * beyond;
    let place = (x - from).rem_euclid(pattern) / pattern;
    let to_middle = (place - 0.5).abs();
    let dim = 136. / 255.;
    let opacity = if to_middle < 0.1 {
        1. - (1. - dim) * to_middle / 0.1
    } else {
        dim + (1. - dim) * (to_middle - 0.1) / 0.4
    };
    Shade { opacity, white: 0. }
}

fn strip(x: f32, part: f32, color: Color) -> Div {
    let shade = shade(PHONE_APP, x + STRIP / 2., SIZE, part);
    let logo = |color| {
        svg()
            .data(LOGO)
            .absolute()
            .left(px(-x))
            .size(px(SIZE))
            .text_color(color)
    };
    div()
        .absolute()
        .left(px(x))
        .w(px(STRIP))
        .h_full()
        .overflow_hidden()
        .child(logo(color.alpha(shade.opacity)))
        .when(shade.white > 0., |strip| {
            strip.child(logo(Color::WHITE.alpha(shade.white)))
        })
}

/// The logo, and a light that runs over it.
pub(crate) fn splash(theme: &Theme) -> impl IntoElement {
    let color = theme.colors.foreground;
    let logo = div()
        .relative()
        .left(px(NUDGE))
        .size(px(SIZE))
        .with_animation(
            "light",
            Animation::new(ROUND).repeat(),
            move |logo, part| {
                let strips = std::iter::successors(Some(0.), |x| Some(x + STRIP));
                logo.children(
                    strips
                        .take_while(|x| *x < SIZE)
                        .map(|x| strip(x, part, color)),
                )
            },
        );
    moves_window(div())
        .named(STARTUP_SPLASH)
        .role(Role::Image)
        .aria_label("Paseo")
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_8()
        .bg(theme.colors.surface0)
        .child(logo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(one: f32, two: f32) -> bool {
        (one - two).abs() < 0.001
    }

    /// The red of the logo's pixels from 18 points on, every 6, on the dark theme. Measured in the
    /// original's web page after so many milliseconds.
    #[rustfmt::skip]
    const MEASURED: [(f32, [f32; 12]); 5] = [
        (0., [170., 175., 179., 185., 189., 194., 198., 203., 209., 213., 217., 222.]),
        (225., [212., 193., 174., 155., 147., 151., 156., 161., 166., 170., 175., 179.]),
        (450., [152., 146., 157., 176., 195., 213., 232., 249., 231., 212., 193., 174.]),
        (1125., [222., 226., 232., 237., 241., 245., 250., 246., 241., 236., 231., 227.]),
        (1575., [174., 155., 147., 151., 156., 161., 166., 170., 175., 179., 185., 189.]),
    ];

    #[test]
    fn the_light_of_the_web_page_is_as_in_the_original() {
        let (ground, logo) = (24., 250.);
        for (time, reds) in MEASURED {
            let columns = (0_u8..).map(|column| 18.25 + 6. * f32::from(column));
            for (x, red) in columns.zip(reds) {
                let shade = shade(false, x, 96., time / 1800.);
                let drawn = ground + shade.opacity * (logo - ground);
                assert!(
                    (drawn - red).abs() <= 2.,
                    "{drawn}, not {red}, at {x} after {time}"
                );
            }
        }
    }

    #[test]
    fn the_light_of_the_phone_app_is_white_and_starts_beside_the_logo() {
        let at = |x, part| shade(true, x, 182., part);
        assert!(near(at(0., 0.).white, 0.));
        assert!(near(at(182., 1.).white, 0.));
        // Half way, its left edge is at 91.
        assert!(near(at(91., 0.5).white, 0.));
        assert!(near(at(151., 0.5).white, 0.4));
        assert!(near(at(151., 0.5).opacity, 1.));
    }
}
