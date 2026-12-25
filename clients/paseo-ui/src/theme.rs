//! Paseo's themes: their colors, shadows and sizes.
//!
//! A theme picks a few colors, and the others follow from them. `tests/original-themes.json` holds
//! what Paseo makes of the same picks.

use gpui::{
    App, BoxShadow, Context, Global, Pixels, Subscription, Window, WindowAppearance, point, px,
};

use crate::color::Color;

/// What the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preference {
    /// Light or dark, as the system is.
    #[default]
    Auto,
    Always(ThemeName),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeName {
    Light,
    Dark,
    Zinc,
    Midnight,
    Claude,
    Ghostty,
    Nikus,
    PureBlack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Light,
    Dark,
}

/// The width of a chat as long as nobody chose another one.
const CONTENT_WIDTH: Pixels = px(820.);

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    pub scheme: Scheme,
    pub colors: Colors,
    pub shadows: Shadows,
    pub font_sizes: FontSizes,
    /// The widest that a chat and what stands with it get. See [`set_content_width`].
    pub content_width: Pixels,
}

/// The names are Paseo's.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize), serde(rename_all = "camelCase"))]
pub struct Colors {
    pub surface0: Color,
    pub surface1: Color,
    pub surface2: Color,
    pub surface3: Color,
    pub surface4: Color,
    pub surface_hover: Color,
    pub surface_selected: Color,
    pub surface_sidebar: Color,
    pub surface_sidebar_hover: Color,
    pub surface_sidebar_selected: Color,
    pub surface_workspace: Color,
    pub surface_segment_thumb: Color,
    pub border_segment_thumb: Color,
    pub interaction_highlight: Color,
    pub tree_guide: Color,
    pub foreground: Color,
    pub foreground_muted: Color,
    pub foreground_extra_muted: Color,
    pub foreground_sidebar_hover: Color,
    pub foreground_sidebar_selected: Color,
    pub border: Color,
    pub border_accent: Color,
    pub border_focus: Color,
    pub accent: Color,
    pub accent_bright: Color,
    pub accent_foreground: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub success: Color,
    pub background: Color,
    pub popover: Color,
    pub popover_foreground: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub muted_foreground: Color,
    pub ring: Color,
    #[cfg_attr(test, serde(flatten))]
    pub signals: Signals,
    pub terminal: Terminal,
}

/// The colors that tell how something is. All themes of a scheme share them.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize), serde(rename_all = "camelCase"))]
pub struct Signals {
    pub diff_addition: Color,
    pub diff_deletion: Color,
    pub status_success: Color,
    pub status_danger: Color,
    pub status_warning: Color,
    pub status_merged: Color,
    pub status_success_tint: Color,
    pub status_danger_tint: Color,
    pub status_warning_tint: Color,
    pub status_dot_success: Color,
    pub status_dot_danger: Color,
    pub status_dot_warning: Color,
    pub status_dot_running: Color,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize), serde(rename_all = "camelCase"))]
pub struct Terminal {
    pub background: Color,
    pub foreground: Color,
    pub cursor: Color,
    pub cursor_accent: Color,
    pub selection_background: Color,
    pub selection_foreground: Color,
    pub black: Color,
    pub red: Color,
    pub green: Color,
    pub yellow: Color,
    pub blue: Color,
    pub magenta: Color,
    pub cyan: Color,
    pub white: Color,
    pub bright_black: Color,
    pub bright_red: Color,
    pub bright_green: Color,
    pub bright_yellow: Color,
    pub bright_blue: Color,
    pub bright_magenta: Color,
    pub bright_cyan: Color,
    pub bright_white: Color,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shadows {
    pub sm: Shadow,
    pub md: Shadow,
    pub lg: Shadow,
}

/// A shadow that falls straight down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub color: Color,
    pub drop: Pixels,
    /// As a browser counts it.
    pub blur: Pixels,
}

impl Shadow {
    pub fn cast(self) -> BoxShadow {
        BoxShadow {
            color: self.color.into(),
            offset: point(px(0.), self.drop),
            // GPUI's is how far half of it reaches, and that of a browser is twice as much.
            blur_radius: self.blur / 2.,
            spread_radius: px(0.),
            inset: false,
        }
    }
}

/// The user can change them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontSizes {
    pub code: Pixels,
    pub content: Pixels,
    pub sm: Pixels,
    pub base: Pixels,
    pub lg: Pixels,
    pub xl: Pixels,
    pub xl2: Pixels,
    pub xl3: Pixels,
    pub xl4: Pixels,
}

/// Paseo's rounding of corners. GPUI's `rounded_sm` and `rounded_xs` are other sizes. Its spaces, as
/// in `p_2`, are the same as Paseo's.
pub mod radius {
    use gpui::{Pixels, px};

    pub const SM: Pixels = px(2.);
    pub const BASE: Pixels = px(4.);
    pub const MD: Pixels = px(6.);
    pub const LG: Pixels = px(8.);
    pub const XL: Pixels = px(12.);
    pub const XL2: Pixels = px(16.);
    pub const FULL: Pixels = px(9999.);
}

pub mod icon {
    use gpui::{Pixels, px};

    pub const XS: Pixels = px(12.);
    pub const SM: Pixels = px(14.);
    pub const MD: Pixels = px(16.);
    pub const LG: Pixels = px(20.);
    /// Where a finger uses them.
    pub const TOUCH_MD: Pixels = px(20.);
    pub const TOUCH_LG: Pixels = px(24.);
}

/// What a theme picks.
struct Picks {
    scheme: Scheme,
    /// `surface0` to `surface4`.
    surfaces: [Color; 5],
    sidebar: Color,
    foreground: Color,
    muted: Color,
    extra_muted: Color,
    accent: Color,
    accent_bright: Color,
    accent_foreground: Color,
    destructive: Color,
    terminal_black: Color,
    terminal_bright_black: Color,
}

const fn hex(rgb: u32) -> Color {
    Color::hex(rgb)
}

const LIGHT: Picks = Picks {
    scheme: Scheme::Light,
    surfaces: [
        hex(0xffffff),
        hex(0xfafafa),
        hex(0xf4f4f5),
        hex(0xe4e4e7),
        hex(0xd4d4d8),
    ],
    sidebar: hex(0xf4f4f5),
    foreground: hex(0x1a1a1e),
    muted: hex(0x71717a),
    extra_muted: hex(0xa1a1aa),
    accent: hex(0x20744a),
    accent_bright: hex(0x239956),
    accent_foreground: Color::WHITE,
    destructive: hex(0xb04138),
    terminal_black: hex(0x1a1a1e),
    terminal_bright_black: hex(0x3f3f46),
};

/// Paseo's own, with a slight green.
const DARK: Picks = Picks {
    scheme: Scheme::Dark,
    surfaces: [
        hex(0x181b1a),
        hex(0x1e2120),
        hex(0x272a29),
        hex(0x434645),
        hex(0x595b5b),
    ],
    sidebar: hex(0x141716),
    foreground: hex(0xfafafa),
    muted: hex(0xa1a5a4),
    extra_muted: hex(0x717574),
    accent: hex(0x20744a),
    accent_bright: hex(0x7ccba0),
    accent_foreground: Color::WHITE,
    destructive: hex(0xc64f43),
    terminal_black: hex(0x141716),
    terminal_bright_black: hex(0x434645),
};

const ZINC: Picks = Picks {
    surfaces: [
        hex(0x18181b),
        hex(0x1f1f22),
        hex(0x27272a),
        hex(0x3f3f46),
        hex(0x52525b),
    ],
    sidebar: hex(0x131316),
    muted: hex(0xa1a1aa),
    extra_muted: hex(0x71717a),
    accent: hex(0xe4e4e7),
    accent_bright: hex(0xfafafa),
    accent_foreground: hex(0x18181b),
    destructive: hex(0xc44a4a),
    terminal_black: hex(0x131316),
    terminal_bright_black: hex(0x3f3f46),
    ..DARK
};

const MIDNIGHT: Picks = Picks {
    surfaces: [
        hex(0x161820),
        hex(0x1c1e27),
        hex(0x252731),
        hex(0x3c3e4c),
        hex(0x535564),
    ],
    sidebar: hex(0x121420),
    muted: hex(0x9a9db0),
    extra_muted: hex(0x6b6e82),
    accent: hex(0x3b6fcf),
    accent_bright: hex(0x7eaaeb),
    destructive: hex(0xc44a52),
    terminal_black: hex(0x121420),
    terminal_bright_black: hex(0x3c3e4c),
    ..DARK
};

const CLAUDE: Picks = Picks {
    surfaces: [
        hex(0x1f1f1e),
        hex(0x262523),
        hex(0x2f2d2b),
        hex(0x4a4745),
        hex(0x605d5b),
    ],
    sidebar: hex(0x1a1918),
    muted: hex(0xada9a5),
    extra_muted: hex(0x78746f),
    accent: hex(0xd97757),
    accent_bright: hex(0xe89a7f),
    destructive: hex(0xcf513e),
    terminal_black: hex(0x1a1918),
    terminal_bright_black: hex(0x4a4745),
    ..DARK
};

const GHOSTTY: Picks = Picks {
    surfaces: [
        hex(0x282c34),
        hex(0x2f333d),
        hex(0x383c48),
        hex(0x4a4f5e),
        hex(0x5b6175),
    ],
    sidebar: hex(0x21252d),
    muted: hex(0xc8ccd8),
    extra_muted: hex(0xa0a4b2),
    accent: hex(0x3570e0),
    accent_bright: hex(0xb4d0fc),
    destructive: hex(0xc44a55),
    terminal_black: hex(0x21252d),
    terminal_bright_black: hex(0x4a4f5e),
    ..DARK
};

const NIKUS: Picks = Picks {
    surfaces: [
        hex(0x222222),
        hex(0x262626),
        hex(0x2f2e2c),
        hex(0x42403c),
        hex(0x58554f),
    ],
    sidebar: hex(0x222222),
    foreground: hex(0xdad7cb),
    muted: hex(0x9b968c),
    extra_muted: hex(0x75716a),
    accent: hex(0xe1cd81),
    accent_bright: hex(0xecdca0),
    accent_foreground: hex(0x1e1d1b),
    destructive: hex(0xc75044),
    terminal_black: hex(0x1b1b19),
    terminal_bright_black: hex(0x4e4c47),
    ..DARK
};

const PURE_BLACK: Picks = Picks {
    surfaces: [
        hex(0x000000),
        hex(0x0a0a0a),
        hex(0x181818),
        hex(0x303030),
        hex(0x454545),
    ],
    sidebar: hex(0x000000),
    muted: hex(0xa1a1aa),
    extra_muted: hex(0x71717a),
    destructive: hex(0xc44a4a),
    terminal_black: hex(0x595959),
    terminal_bright_black: hex(0x8a8a8a),
    ..DARK
};

/// How far derived colors are from what they are painted on, as contrasts.
struct Steps {
    page_hover: f64,
    page_selected: f64,
    sidebar_hover: f64,
    sidebar_selected: f64,
    tree_guide: f64,
    border: f64,
    border_accent: f64,
    border_focus: f64,
}

impl Scheme {
    fn steps(self) -> Steps {
        match self {
            Self::Light => Steps {
                page_hover: 1.11,
                page_selected: 1.21,
                sidebar_hover: 1.15,
                sidebar_selected: 1.35,
                tree_guide: 1.47,
                border: 1.12,
                border_accent: 1.2,
                border_focus: 1.44,
            },
            Self::Dark => Steps {
                page_hover: 1.11,
                page_selected: 1.245,
                sidebar_hover: 1.11,
                sidebar_selected: 1.245,
                tree_guide: 1.35,
                border: 1.09,
                border_accent: 1.16,
                border_focus: 1.36,
            },
        }
    }

    fn signals(self) -> Signals {
        match self {
            Self::Light => Signals {
                diff_addition: hex(0x15803d),
                diff_deletion: hex(0xb91c1c),
                status_dot_success: hex(0x299f51),
                status_dot_danger: hex(0xf12e2f),
                status_dot_warning: hex(0xb37824),
                status_dot_running: hex(0x268ae0),
                ..statuses([0x3e704a, 0x9d433b, 0x7b5d39, 0x7347af], 0x1f)
            },
            Self::Dark => Signals {
                diff_addition: hex(0x4ade80),
                diff_deletion: hex(0xef4444),
                status_dot_success: hex(0x35c264),
                status_dot_danger: hex(0xf7796d),
                status_dot_warning: hex(0xdb932e),
                status_dot_running: hex(0x5caaf6),
                ..statuses([0x6cb17b, 0xd8847b, 0xc09664, 0xa890d5], 0x29)
            },
        }
    }

    fn shadows(self) -> Shadows {
        let shadow = |alpha, drop, blur| Shadow {
            color: Color::BLACK.alpha(alpha),
            drop: px(drop),
            blur: px(blur),
        };
        match self {
            Self::Light => Shadows {
                sm: shadow(0.08, 2., 8.),
                md: shadow(0.04, 4., 16.),
                lg: shadow(0.08, 8., 24.),
            },
            Self::Dark => Shadows {
                sm: shadow(0.25, 2., 4.),
                md: shadow(0.2, 4., 8.),
                lg: shadow(0.4, 12., 24.),
            },
        }
    }
}

/// Success, danger, warning and merged. The first three also tint badges. The rest is left to the
/// caller.
fn statuses([success, danger, warning, merged]: [u32; 4], tint: u8) -> Signals {
    let tinted = |color| hex(color).alpha(f32::from(tint) / 255.);
    Signals {
        diff_addition: Color::TRANSPARENT,
        diff_deletion: Color::TRANSPARENT,
        status_success: hex(success),
        status_danger: hex(danger),
        status_warning: hex(warning),
        status_merged: hex(merged),
        status_success_tint: tinted(success),
        status_danger_tint: tinted(danger),
        status_warning_tint: tinted(warning),
        status_dot_success: Color::TRANSPARENT,
        status_dot_danger: Color::TRANSPARENT,
        status_dot_warning: Color::TRANSPARENT,
        status_dot_running: Color::TRANSPARENT,
    }
}

impl Picks {
    fn terminal(&self) -> Terminal {
        let ansi = match self.scheme {
            Scheme::Light => [
                0xdc2626, 0x16a34a, 0xca8a04, 0x2563eb, 0x9333ea, 0x0891b2, 0xffffff, 0xef4444,
                0x22c55e, 0xf59e0b, 0x3b82f6, 0xa855f7, 0x06b6d4, 0xfafafa,
            ],
            Scheme::Dark => [
                0xe07070, 0x5dba80, 0xd4a44a, 0x6a9de0, 0xb07ad0, 0x4aabb8, 0xd4d4d8, 0xe89090,
                0x7ecf9a, 0xe0be6e, 0x8ab4e8, 0xc49ae0, 0x6ec2cc, 0xf0f0f2,
            ],
        };
        #[rustfmt::skip]
        let [
            red, green, yellow, blue, magenta, cyan, white,
            bright_red, bright_green, bright_yellow, bright_blue, bright_magenta, bright_cyan, bright_white,
        ] = ansi.map(hex);
        Terminal {
            background: self.surfaces[0],
            foreground: self.foreground,
            cursor: self.foreground,
            cursor_accent: self.surfaces[0],
            selection_background: match self.scheme {
                Scheme::Light => Color::BLACK.alpha(0.15),
                Scheme::Dark => Color::WHITE.alpha(0.2),
            },
            selection_foreground: self.foreground,
            black: self.terminal_black,
            red,
            green,
            yellow,
            blue,
            magenta,
            cyan,
            white,
            bright_black: self.terminal_bright_black,
            bright_red,
            bright_green,
            bright_yellow,
            bright_blue,
            bright_magenta,
            bright_cyan,
            bright_white,
        }
    }

    fn colors(&self) -> Colors {
        let [surface0, surface1, surface2, surface3, surface4] = self.surfaces;
        let (foreground, sidebar) = (self.foreground, self.sidebar);
        let steps = self.scheme.steps();
        let light = self.scheme == Scheme::Light;
        Colors {
            surface0,
            surface1,
            surface2,
            surface3,
            surface4,
            surface_hover: surface0.step(foreground, steps.page_hover),
            surface_selected: surface0.step(foreground, steps.page_selected),
            surface_sidebar: sidebar,
            surface_sidebar_hover: sidebar.step(foreground, steps.sidebar_hover),
            surface_sidebar_selected: sidebar.step(foreground, steps.sidebar_selected),
            surface_workspace: if light { surface0 } else { surface1 },
            surface_segment_thumb: if light { surface0 } else { surface3 },
            border_segment_thumb: if light {
                Color::TRANSPARENT
            } else {
                Color::WHITE.alpha(0.08)
            },
            interaction_highlight: if light {
                Color::BLACK.alpha(0.06)
            } else {
                Color::WHITE.alpha(0.08)
            },
            tree_guide: foreground.veil(sidebar, steps.tree_guide),
            foreground,
            foreground_muted: self.muted,
            foreground_extra_muted: self.extra_muted,
            foreground_sidebar_hover: self.extra_muted,
            foreground_sidebar_selected: self.extra_muted,
            border: foreground.veil(surface0, steps.border),
            border_accent: foreground.veil(surface0, steps.border_accent),
            border_focus: foreground.veil(surface0, steps.border_focus),
            accent: self.accent,
            accent_bright: self.accent_bright,
            accent_foreground: self.accent_foreground,
            destructive: self.destructive,
            destructive_foreground: Color::WHITE,
            success: self.accent,
            background: surface0,
            popover: if light { surface0 } else { surface2 },
            popover_foreground: foreground,
            // The light theme picks these two itself.
            primary: if light { hex(0x18181b) } else { foreground },
            primary_foreground: if light { hex(0xfafafa) } else { surface0 },
            muted_foreground: self.muted,
            ring: self.accent,
            signals: self.scheme.signals(),
            terminal: self.terminal(),
        }
    }
}

impl ThemeName {
    /// In the order in which Paseo offers them.
    pub const ALL: [Self; 8] = [
        Self::Light,
        Self::Dark,
        Self::Zinc,
        Self::Midnight,
        Self::Claude,
        Self::Ghostty,
        Self::Nikus,
        Self::PureBlack,
    ];

    pub fn theme(self) -> Theme {
        let picks = match self {
            Self::Light => LIGHT,
            Self::Dark => DARK,
            Self::Zinc => ZINC,
            Self::Midnight => MIDNIGHT,
            Self::Claude => CLAUDE,
            Self::Ghostty => GHOSTTY,
            Self::Nikus => NIKUS,
            Self::PureBlack => PURE_BLACK,
        };
        Theme {
            scheme: picks.scheme,
            colors: picks.colors(),
            shadows: picks.scheme.shadows(),
            font_sizes: FontSizes::default(),
            content_width: CONTENT_WIDTH,
        }
    }
}

impl FontSizes {
    /// As Paseo's app scales them. The sizes of content and code do not follow the interface.
    pub fn new(interface: u32, content: u32, code: u32) -> Self {
        let own = Self::default();
        let scale = f64::from(interface) / f64::from(own.base);
        let scaled = |size: Pixels| px((f64::from(size) * scale).round() as f32);
        Self {
            code: px(code as f32),
            content: px(content as f32),
            sm: scaled(own.sm),
            base: scaled(own.base),
            lg: scaled(own.lg),
            xl: scaled(own.xl),
            xl2: scaled(own.xl2),
            xl3: scaled(own.xl3),
            xl4: scaled(own.xl4),
        }
    }
}

impl Default for FontSizes {
    fn default() -> Self {
        Self {
            code: px(12.),
            content: px(15.),
            sm: px(12.),
            base: px(14.),
            lg: px(16.),
            xl: px(18.),
            xl2: px(20.),
            xl3: px(22.),
            xl4: px(26.),
        }
    }
}

impl Preference {
    pub fn resolve(self, system: WindowAppearance) -> ThemeName {
        match (self, system) {
            (Self::Always(name), _) => name,
            (Self::Auto, WindowAppearance::Light | WindowAppearance::VibrantLight) => {
                ThemeName::Light
            }
            (Self::Auto, WindowAppearance::Dark | WindowAppearance::VibrantDark) => ThemeName::Dark,
        }
    }
}

/// The theme that the whole app shows.
struct Active {
    preference: Preference,
    name: ThemeName,
    theme: Theme,
}

impl Global for Active {}

/// Gives every view the theme.
pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    /// Panics before [`init`].
    fn theme(&self) -> &Theme {
        &self.global::<Active>().theme
    }
}

/// Call this before the first window opens.
pub fn init(preference: Preference, cx: &mut App) {
    let name = preference.resolve(cx.window_appearance());
    let theme = name.theme();
    cx.set_global(Active {
        preference,
        name,
        theme,
    });
}

pub fn prefer(preference: Preference, window: &Window, cx: &mut App) {
    cx.global_mut::<Active>().preference = preference;
    follow_system(window, cx);
}

/// Calls `act` whenever there may be another theme, for views that keep something of it.
pub fn on_change<V: 'static>(
    cx: &mut Context<V>,
    act: impl FnMut(&mut V, &mut Context<V>) + 'static,
) -> Subscription {
    cx.observe_global::<Active>(act)
}

pub(crate) fn follow_system(window: &Window, cx: &mut App) {
    let active = cx.global::<Active>();
    let name = active.preference.resolve(window.appearance());
    if name != active.name {
        let active = cx.global_mut::<Active>();
        active.name = name;
        let (font_sizes, content_width) = (active.theme.font_sizes, active.theme.content_width);
        active.theme = Theme {
            font_sizes,
            content_width,
            ..name.theme()
        };
        cx.refresh_windows();
    }
}

/// They stay when the theme changes.
pub fn set_font_sizes(sizes: FontSizes, cx: &mut App) {
    if cx.theme().font_sizes != sizes {
        cx.global_mut::<Active>().theme.font_sizes = sizes;
        cx.refresh_windows();
    }
}

/// Nothing means all the space there is. It stays when the theme changes.
pub fn set_content_width(most: Option<Pixels>, cx: &mut App) {
    let width = most.unwrap_or(Pixels::MAX);
    if cx.theme().content_width != width {
        cx.global_mut::<Active>().theme.content_width = width;
        cx.refresh_windows();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::Value;

    use super::*;

    impl serde::Serialize for Color {
        fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
            to.collect_str(self)
        }
    }

    /// Every way in which a theme of Paseo writes a color.
    fn read(text: &str) -> Color {
        let channel = |at| u32::from_str_radix(&text[at..at + 2], 16).unwrap();
        if text == "transparent" {
            return Color::TRANSPARENT;
        }
        if text.starts_with('#') {
            let color = Color::hex(u32::from_str_radix(&text[1..7], 16).unwrap());
            return match text.len() {
                7 => color,
                9 => color.alpha(channel(7) as f32 / 255.),
                _ => panic!("{text}"),
            };
        }
        let parts = text
            .strip_prefix("rgba(")
            .and_then(|text| text.strip_suffix(')'));
        let parts: Vec<f32> = parts
            .unwrap_or_else(|| panic!("{text}"))
            .split(", ")
            .map(|part| part.parse().unwrap())
            .collect();
        let [red, green, blue, alpha] = parts[..] else {
            panic!("{text}")
        };
        let rgb = u32::from_be_bytes([0, red as u8, green as u8, blue as u8]);
        Color::hex(rgb).alpha(alpha)
    }

    /// All colors under their names, written the same way.
    fn flat(colors: &Value) -> BTreeMap<String, String> {
        let mut all = BTreeMap::new();
        for (name, value) in colors.as_object().unwrap() {
            match value {
                Value::String(text) => {
                    all.insert(name.clone(), read(text).to_string());
                }
                inner => all.extend(
                    flat(inner)
                        .into_iter()
                        .map(|(key, value)| (format!("{name}.{key}"), value)),
                ),
            }
        }
        all
    }

    fn original() -> Value {
        serde_json::from_str(include_str!("../tests/original-themes.json")).unwrap()
    }

    #[test]
    fn every_color_is_the_original_one() {
        let original = original();
        let themes = original["themes"].as_object().unwrap();
        assert_eq!(themes.len(), ThemeName::ALL.len());
        for name in ThemeName::ALL {
            let theme = name.theme();
            let expected = &themes[&format!("{name:?}")];
            let ours = serde_json::to_value(&theme.colors).unwrap();
            assert_eq!(flat(&ours), flat(&expected["colors"]), "{name:?}");
            assert_eq!(
                expected["colorScheme"],
                format!("{:?}", theme.scheme).to_lowercase()
            );

            let Shadows { sm, md, lg } = theme.shadows;
            for (size, shadow) in [("sm", sm), ("md", md), ("lg", lg)] {
                let expected = &expected["shadow"][size];
                assert_eq!(
                    shadow.color,
                    read(expected["shadowColor"].as_str().unwrap())
                );
                assert_eq!(shadow.drop, pixels(&expected["shadowOffset"]["height"]));
                assert_eq!(expected["shadowOffset"]["width"], 0);
                assert_eq!(shadow.blur, pixels(&expected["shadowRadius"]));
            }
        }
    }

    fn pixels(value: &Value) -> Pixels {
        px(value.as_f64().unwrap() as f32)
    }

    #[test]
    fn every_size_is_the_original_one() {
        let sizes = &original()["sizes"];
        let check = |kind: &str, ours: &[(&str, Pixels)]| {
            let expected: BTreeMap<_, _> = sizes[kind]
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, value)| (name.as_str(), pixels(value)))
                .collect();
            assert_eq!(ours.iter().copied().collect::<BTreeMap<_, _>>(), expected);
        };
        let fonts = FontSizes::default();
        check(
            "fontSize",
            &[
                ("code", fonts.code),
                ("content", fonts.content),
                ("sm", fonts.sm),
                ("base", fonts.base),
                ("lg", fonts.lg),
                ("xl", fonts.xl),
                ("2xl", fonts.xl2),
                ("3xl", fonts.xl3),
                ("4xl", fonts.xl4),
            ],
        );
        check(
            "borderRadius",
            &[
                ("none", px(0.)),
                ("sm", radius::SM),
                ("base", radius::BASE),
                ("md", radius::MD),
                ("lg", radius::LG),
                ("xl", radius::XL),
                ("2xl", radius::XL2),
                ("full", radius::FULL),
            ],
        );
        check(
            "iconSize",
            &[
                ("xs", icon::XS),
                ("sm", icon::SM),
                ("md", icon::MD),
                ("lg", icon::LG),
            ],
        );
        // Then `p_2` is Paseo's `spacing[2]`.
        for (step, size) in sizes["spacing"].as_object().unwrap() {
            assert_eq!(pixels(size), px(step.parse::<f32>().unwrap() * 4.));
        }
    }

    #[test]
    fn auto_goes_with_the_system() {
        let auto = Preference::Auto;
        assert_eq!(auto.resolve(WindowAppearance::Light), ThemeName::Light);
        assert_eq!(auto.resolve(WindowAppearance::VibrantDark), ThemeName::Dark);
        let always = Preference::Always(ThemeName::Nikus);
        assert_eq!(always.resolve(WindowAppearance::Light), ThemeName::Nikus);
    }
}
