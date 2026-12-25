//! The colors that a terminal tells programs about.

use crate::cell::Rgb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorScheme {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    foreground: Rgb,
    background: Rgb,
    cursor: Rgb,
}

const DEFAULT_BACKGROUND: Rgb = Rgb {
    red: 0x0b,
    green: 0x0b,
    blue: 0x0b,
};
const DEFAULT_FOREGROUND: Rgb = Rgb {
    red: 0xe6,
    green: 0xe6,
    blue: 0xe6,
};

impl Default for Palette {
    fn default() -> Self {
        Self::from_hex(None, None, None)
    }
}

impl Palette {
    pub const fn new(foreground: Rgb, background: Rgb, cursor: Rgb) -> Self {
        Self {
            foreground,
            background,
            cursor,
        }
    }

    /// From the colors that a client sends. One that is missing or that is no hex color gets
    /// Paseo's default. Programs cannot be told about transparency, so it is mixed in.
    pub fn from_hex(
        foreground: Option<&str>,
        background: Option<&str>,
        cursor: Option<&str>,
    ) -> Self {
        let resolve = |text: Option<&str>, otherwise, behind| {
            text.and_then(parse)
                .map_or(otherwise, |(color, alpha)| over(color, alpha, behind))
        };
        let cursor = cursor.or(foreground);
        let background = resolve(background, DEFAULT_BACKGROUND, DEFAULT_BACKGROUND);
        let foreground = resolve(foreground, DEFAULT_FOREGROUND, background);
        let cursor = resolve(cursor, foreground, background);
        Self::new(foreground, background, cursor)
    }

    pub const fn foreground(&self) -> Rgb {
        self.foreground
    }

    pub const fn background(&self) -> Rgb {
        self.background
    }

    pub const fn cursor(&self) -> Rgb {
        self.cursor
    }

    pub fn scheme(&self) -> ColorScheme {
        let Rgb { red, green, blue } = self.background;
        let light = 0.2126 * f64::from(red) + 0.7152 * f64::from(green) + 0.0722 * f64::from(blue);
        if light / 255. >= 0.5 {
            ColorScheme::Light
        } else {
            ColorScheme::Dark
        }
    }
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, with or without the `#`.
fn parse(text: &str) -> Option<(Rgb, u8)> {
    let text = text.trim();
    let digits: Vec<u8> = text
        .strip_prefix('#')
        .unwrap_or(text)
        .chars()
        .map(|digit| digit.to_digit(16).map(|value| value as u8))
        .collect::<Option<_>>()?;
    let channels: Vec<u8> = match digits.len() {
        3 | 4 => digits.iter().map(|digit| digit * 17).collect(),
        6 | 8 => digits
            .chunks(2)
            .map(|pair| pair[0] * 16 + pair[1])
            .collect(),
        _ => return None,
    };
    let color = Rgb {
        red: channels[0],
        green: channels[1],
        blue: channels[2],
    };
    Some((color, channels.get(3).copied().unwrap_or(0xff)))
}

fn over(color: Rgb, alpha: u8, behind: Rgb) -> Rgb {
    let mix = |color: u8, behind: u8| {
        let (color, behind) = (f64::from(color), f64::from(behind));
        // Never negative, so this rounds halves up as JavaScript does.
        (behind + (color - behind) * (f64::from(alpha) / 255.)).round() as u8
    };
    Rgb {
        red: mix(color.red, behind.red),
        green: mix(color.green, behind.green),
        blue: mix(color.blue, behind.blue),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rgb(red: u8, green: u8, blue: u8) -> Rgb {
        Rgb { red, green, blue }
    }

    #[test]
    fn it_reads_every_way_to_write_a_color() {
        let color = |text| Palette::from_hex(Some(text), Some("#000"), None).foreground();
        assert_eq!(color("#a1B"), rgb(0xaa, 0x11, 0xbb));
        assert_eq!(color(" a1b2c3 "), rgb(0xa1, 0xb2, 0xc3));
        assert_eq!(color("#ffffff80"), rgb(128, 128, 128));
        assert_eq!(color("#fff0"), rgb(0, 0, 0));
        for wrong in ["", "#", "#12345", "red", "#ggg", "##123", "日本"] {
            assert_eq!(color(wrong), DEFAULT_FOREGROUND, "{wrong}");
        }
    }

    #[test]
    fn the_cursor_takes_the_color_of_the_text() {
        let palette = Palette::from_hex(Some("#123456"), None, None);
        assert_eq!(palette.cursor(), rgb(0x12, 0x34, 0x56));
        // As in Paseo, a cursor color that cannot be read falls back in the same way.
        let palette = Palette::from_hex(Some("#123456"), None, Some("red"));
        assert_eq!(palette.cursor(), rgb(0x12, 0x34, 0x56));
        assert_eq!(Palette::default().cursor(), DEFAULT_FOREGROUND);
    }

    #[test]
    fn the_background_decides_the_scheme() {
        let scheme = |text| Palette::from_hex(None, Some(text), None).scheme();
        assert_eq!(scheme("#7f7f7f"), ColorScheme::Dark);
        assert_eq!(scheme("#808080"), ColorScheme::Light);
        assert_eq!(scheme("#00ff00"), ColorScheme::Light);
        assert_eq!(scheme("#ff00ff"), ColorScheme::Dark);
    }
}
