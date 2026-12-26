//! The icon and the color of a host.

use paseo_hosts::{Appearance, Badge, Color as Chosen, Machine};
use paseo_ui::color::Color;
use paseo_ui::host_badge::{HostBadge, Ink};
use paseo_ui::icon::Icon;
use paseo_ui::theme::Theme;

pub const fn icon_of(machine: Machine) -> Icon {
    match machine {
        Machine::Server => Icon::Server,
        Machine::Laptop => Icon::Laptop,
        Machine::Desktop => Icon::Monitor,
        Machine::Mini => Icon::Computer,
        Machine::Workstation => Icon::PcCase,
        Machine::Cloud => Icon::Cloud,
        Machine::Container => Icon::Container,
        Machine::Board => Icon::Cpu,
        Machine::Terminal => Icon::Terminal,
    }
}

/// `None` for the usual one.
pub const fn ink_of(color: Chosen) -> Option<Ink> {
    let (light, dark) = match color {
        Chosen::None => return None,
        Chosen::Violet => (0x6d49b5, 0xa392d5),
        Chosen::Sky => (0x3d6985, 0x6aa6ce),
        Chosen::Emerald => (0x3e6e5d, 0x6cae96),
        Chosen::Orange => (0x845838, 0xcc8f64),
        Chosen::Pink => (0x974168, 0xd87da3),
        Chosen::Indigo => (0x5251c2, 0x9299d5),
        Chosen::Teal => (0x3e6d6c, 0x6cacab),
        Chosen::Red => (0x9c4243, 0xd88381),
        Chosen::Amber => (0x716239, 0xb29d64),
        Chosen::Blue => (0x39649e, 0x7ba1d5),
    };
    Some(Ink {
        light: Color::hex(light),
        dark: Color::hex(dark),
    })
}

/// Of an icon or a name.
pub(crate) fn front(color: Chosen, theme: &Theme) -> Color {
    let muted = theme.colors.foreground_muted;
    ink_of(color).map_or(muted, |ink| ink.of(theme))
}

/// Of the disc that stands for it in a menu.
pub(crate) const fn disc(color: Chosen) -> Option<Color> {
    Some(Color::hex(match color {
        Chosen::None => return None,
        Chosen::Violet => 0x7a6aa8,
        Chosen::Sky => 0x3d7ea6,
        Chosen::Emerald => 0x388068,
        Chosen::Orange => 0xa4673a,
        Chosen::Pink => 0xb05c80,
        Chosen::Indigo => 0x6a70b8,
        Chosen::Teal => 0x368080,
        Chosen::Red => 0xb06260,
        Chosen::Amber => 0x8f7838,
        Chosen::Blue => 0x5179b0,
    }))
}

pub(crate) const fn color_name(color: Chosen) -> &'static str {
    match color {
        Chosen::None => "Default",
        Chosen::Violet => "Violet",
        Chosen::Sky => "Sky",
        Chosen::Emerald => "Emerald",
        Chosen::Orange => "Orange",
        Chosen::Pink => "Pink",
        Chosen::Indigo => "Indigo",
        Chosen::Teal => "Teal",
        Chosen::Red => "Red",
        Chosen::Amber => "Amber",
        Chosen::Blue => "Blue",
    }
}

pub(crate) const fn machine_name(machine: Machine) -> &'static str {
    match machine {
        Machine::Server => "Server",
        Machine::Laptop => "Laptop",
        Machine::Desktop => "Desktop",
        Machine::Mini => "Mini",
        Machine::Workstation => "Workstation",
        Machine::Cloud => "Cloud",
        Machine::Container => "Container",
        Machine::Board => "Single-board PC",
        Machine::Terminal => "Terminal",
    }
}

/// What the sidebar shows of a host beside a workspace. `None` if that is nothing.
pub fn badge_of(
    looks: &Appearance,
    machine: Machine,
    name: &str,
    is_local: bool,
) -> Option<HostBadge> {
    let name = match looks.badge(is_local) {
        Badge::Name => Some(name.to_owned().into()),
        Badge::Icon => None,
        Badge::Hidden => return None,
    };
    Some(HostBadge {
        machine: icon_of(machine),
        ink: ink_of(looks.color()),
        name,
    })
}
