//! The icon and the color of a host.

use gpui::prelude::*;
use gpui::{Div, div, px};
use paseo_hosts::{Color as Chosen, Machine};
use paseo_ui::color::Color;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::theme::{Scheme, Theme, icon, radius};

use crate::host::Reach;

pub(crate) const fn icon_of(machine: Machine) -> Icon {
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

/// Of an icon or a name.
pub(crate) const fn front(color: Chosen, theme: &Theme) -> Color {
    let (light, dark) = match color {
        Chosen::None => return theme.colors.foreground_muted,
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
    Color::hex(match theme.scheme {
        Scheme::Light => light,
        Scheme::Dark => dark,
    })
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

pub(crate) const fn reach_color(reach: Reach, theme: &Theme) -> Color {
    match reach {
        Reach::Online => theme.colors.signals.status_success,
        Reach::Connecting => theme.colors.signals.status_warning,
        Reach::Offline => theme.colors.signals.status_danger,
    }
}

/// What the sidebar shows of a host beside a workspace.
pub(crate) fn badge(
    (machine, color): (Machine, Chosen),
    label: Option<gpui::SharedString>,
    theme: &Theme,
) -> Div {
    let color = front(color, theme);
    div()
        .flex()
        .items_center()
        .gap(px(3.))
        .min_w(icon::XS)
        .child(
            icon_of(machine)
                .draw(icon::XS, Sizing::Pointer)
                .text_color(color),
        )
        .children(label.map(|label| {
            div()
                .min_w_0()
                .truncate()
                .text_size(theme.font_sizes.sm)
                .line_height(px(16.))
                .text_color(color)
                .child(label)
        }))
}

pub(crate) fn dot(reach: Reach, theme: &Theme) -> Div {
    div()
        .flex_none()
        .size_2()
        .rounded(radius::FULL)
        .bg(reach_color(reach, theme))
}
