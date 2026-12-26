//! What a profile looks like.

use gpui::prelude::*;
use gpui::{Pixels, Svg};
use paseo_composer::profiles::{Glyph, Hue, Look, Profile};
use paseo_ui::color::Color;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::theme::{Scheme, Theme};

const fn icon_of(glyph: Glyph) -> Icon {
    match glyph {
        Glyph::Code => Icon::Code,
        Glyph::Terminal => Icon::Terminal,
        Glyph::Bug => Icon::Bug,
        Glyph::Wrench => Icon::Wrench,
        Glyph::Hammer => Icon::Hammer,
        Glyph::Flask => Icon::FlaskConical,
        Glyph::TestTube => Icon::TestTube,
        Glyph::Microscope => Icon::Microscope,
        Glyph::Search => Icon::Search,
        Glyph::Eye => Icon::Eye,
        Glyph::Palette => Icon::Palette,
        Glyph::Feather => Icon::Feather,
        Glyph::Pencil => Icon::Pencil,
        Glyph::FileText => Icon::FileText,
        Glyph::Book => Icon::BookOpen,
        Glyph::Rocket => Icon::Rocket,
        Glyph::Package => Icon::Package,
        Glyph::Boxes => Icon::Boxes,
        Glyph::Server => Icon::Server,
        Glyph::Database => Icon::Database,
        Glyph::Cpu => Icon::Cpu,
        Glyph::Cloud => Icon::Cloud,
        Glyph::Globe => Icon::Globe,
        Glyph::GitBranch => Icon::GitBranch,
        Glyph::Layers => Icon::Layers,
        Glyph::Compass => Icon::Compass,
        Glyph::Brain => Icon::Brain,
        Glyph::Sparkles => Icon::Sparkles,
        Glyph::Shield => Icon::Shield,
    }
}

/// How a hue looks in a theme.
pub const fn color_of(hue: Hue, scheme: Scheme) -> Color {
    let (light, dark) = match hue {
        Hue::Violet => (0x6d49b5, 0xa392d5),
        Hue::Sky => (0x3d6985, 0x6aa6ce),
        Hue::Emerald => (0x3e6e5d, 0x6cae96),
        Hue::Orange => (0x845838, 0xcc8f64),
        Hue::Pink => (0x974168, 0xd87da3),
        Hue::Indigo => (0x5251c2, 0x9299d5),
        Hue::Teal => (0x3e6d6c, 0x6cacab),
        Hue::Red => (0x9c4243, 0xd88381),
        Hue::Amber => (0x716239, 0xb29d64),
        Hue::Blue => (0x39649e, 0x7ba1d5),
    };
    Color::hex(match scheme {
        Scheme::Light => light,
        Scheme::Dark => dark,
    })
}

pub(super) fn draw_look_of(profile: &Profile, size: Pixels, theme: &Theme) -> Svg {
    draw_look(profile.look, &profile.provider, size, theme)
}

/// Without a glyph of its own, a profile has the one of its provider.
pub fn draw_look(look: Look, provider: &str, size: Pixels, theme: &Theme) -> Svg {
    let icon = look
        .glyph
        .map_or_else(|| Icon::of_provider(provider), icon_of);
    let muted = theme.colors.foreground_muted;
    let color = look.hue.map_or(muted, |hue| color_of(hue, theme.scheme));
    icon.draw(size, Sizing::Pointer).text_color(color)
}
