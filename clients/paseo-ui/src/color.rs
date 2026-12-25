//! Colors as Paseo's themes give them, and the arithmetic with which they derive some from others.

use std::fmt;

use gpui::{Hsla, Rgba};

/// A color in sRGB. Its channels have the 8 bits that a theme gives them, so that a derived color
/// is exactly Paseo's.
#[derive(Clone, Copy, PartialEq)]
pub struct Color {
    channels: [u8; 3],
    alpha: f32,
}

impl Color {
    pub const TRANSPARENT: Self = Self::hex(0).alpha(0.);
    pub const WHITE: Self = Self::hex(0xffffff);
    pub const BLACK: Self = Self::hex(0);

    /// An opaque color, written as in `0x20744A`.
    pub const fn hex(rgb: u32) -> Self {
        assert!(rgb <= 0xffffff, "a color has three channels");
        let [_, red, green, blue] = rgb.to_be_bytes();
        Self {
            channels: [red, green, blue],
            alpha: 1.,
        }
    }

    pub const fn alpha(self, alpha: f32) -> Self {
        assert!(alpha >= 0. && alpha <= 1.);
        Self { alpha, ..self }
    }

    /// Keeps this part of its chroma, and looks as light as before.
    pub(crate) fn muted(self, part: f64) -> Self {
        let [red, green, blue] = self.channels.map(|channel| linear(unit(channel)));
        let long =
            (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
        let middle =
            (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
        let short =
            (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
        // OKLab.
        let light = 0.210_454_255_3 * long + 0.793_617_785 * middle - 0.004_072_046_8 * short;
        let a = 1.977_998_495_1 * long - 2.428_592_205 * middle + 0.450_593_709_9 * short;
        let b = 0.025_904_037_1 * long + 0.782_771_766_2 * middle - 0.808_675_766 * short;
        let (a, b) = (a * part, b * part);
        let long = (light + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let middle = (light - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let short = (light - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
        let channels = [
            4.076_741_662_1 * long - 3.307_711_591_3 * middle + 0.230_969_929_2 * short,
            -1.268_438_004_6 * long + 2.609_757_401_1 * middle - 0.341_319_396_5 * short,
            -0.004_196_086_3 * long - 0.703_418_614_7 * middle + 1.707_614_701 * short,
        ];
        Self {
            channels: channels.map(|channel| byte(gamma(channel))),
            alpha: self.alpha,
        }
    }

    /// How it looks half as strong on this one. A whole button with an opacity would show its
    /// background through its label, because GPUI makes each part of it pale by itself.
    #[must_use]
    pub fn half_on(self, surface: Self) -> Self {
        self.blend(surface, f64::midpoint)
    }

    /// This color at 0, `goal` at 1.
    pub(crate) fn mix(self, goal: Self, part: f32) -> Self {
        self.blend(goal, |from, to| from + (to - from) * f64::from(part))
    }

    /// Its red, green and blue, and how opaque it is.
    pub const fn parts(self) -> ([u8; 3], f32) {
        (self.channels, self.alpha)
    }

    /// Moves towards `goal` until it has this contrast with where it started, or is there.
    pub(crate) fn step(self, goal: Self, contrast: f64) -> Self {
        let (start, end) = (self.luminance(), goal.luminance());
        if start == end {
            return self;
        }
        let wanted = if end > start {
            contrast * (start + 0.05) - 0.05
        } else {
            (start + 0.05) / contrast - 0.05
        };
        let amount = ((wanted - start) / (end - start)).clamp(0., 1.);
        self.blend(goal, |from, to| {
            let (from, to) = (linear(from), linear(to));
            gamma(from + (to - from) * amount)
        })
    }

    /// This color, just opaque enough to have this contrast when it is painted on `surface`.
    pub(crate) fn veil(self, surface: Self, contrast: f64) -> Self {
        let (mut low, mut high) = (0., 1.);
        for _ in 0..8 {
            let middle = (low + high) / 2.;
            let painted = surface.blend(self, |from, to| from + (to - from) * middle);
            if surface.contrast(painted) < contrast {
                low = middle;
            } else {
                high = middle;
            }
        }
        // Paseo writes three digits.
        self.alpha(((high * 1000.).round() / 1000.) as f32)
    }

    /// How it looks on `surface` when only this much of it is there.
    pub(crate) fn over(self, surface: Self, part: f32) -> Self {
        surface.blend(self, |from, to| from + (to - from) * f64::from(part))
    }

    /// The contrast of the WCAG, from 1 to 21. It takes both as opaque.
    pub fn contrast(self, other: Self) -> f64 {
        let (one, two) = (self.luminance(), other.luminance());
        (one.max(two) + 0.05) / (one.min(two) + 0.05)
    }

    fn luminance(self) -> f64 {
        let [red, green, blue] = self.channels.map(|channel| linear(unit(channel)));
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    fn blend(self, other: Self, mix: impl Fn(f64, f64) -> f64) -> Self {
        let mixed = |at: usize| byte(mix(unit(self.channels[at]), unit(other.channels[at])));
        Self {
            channels: [mixed(0), mixed(1), mixed(2)],
            alpha: 1.,
        }
    }
}

fn unit(channel: u8) -> f64 {
    f64::from(channel) / 255.
}

fn byte(channel: f64) -> u8 {
    (channel * 255.).round().clamp(0., 255.) as u8
}

fn linear(channel: f64) -> f64 {
    if channel <= 0.04045 {
        channel / 12.92
    } else {
        ((channel + 0.055) / 1.055).powf(2.4)
    }
}

fn gamma(channel: f64) -> f64 {
    if channel <= 0.0031308 {
        channel * 12.92
    } else {
        1.055 * channel.powf(1. / 2.4) - 0.055
    }
}

impl From<Color> for Rgba {
    fn from(color: Color) -> Self {
        let [r, g, b] = color.channels.map(|channel| f32::from(channel) / 255.);
        let a = color.alpha;
        Self { r, g, b, a }
    }
}

impl From<Color> for Hsla {
    fn from(color: Color) -> Self {
        Rgba::from(color).into()
    }
}

impl From<Color> for gpui::Background {
    fn from(color: Color) -> Self {
        Hsla::from(color).into()
    }
}

impl From<Color> for gpui::Fill {
    fn from(color: Color) -> Self {
        Hsla::from(color).into()
    }
}

/// As in a theme: `#20744a`, or `rgba(0, 0, 0, 0.06)` if it is translucent.
impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [red, green, blue] = self.channels;
        if self.alpha == 1. {
            write!(f, "#{red:02x}{green:02x}{blue:02x}")
        } else {
            write!(f, "rgba({red}, {green}, {blue}, {})", self.alpha)
        }
    }
}

impl fmt::Debug for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
