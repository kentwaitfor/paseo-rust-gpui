//! The host whose pages the list offers.

use gpui::prelude::*;
use gpui::{SharedString, Stateful, div, px};
use paseo_ui::color::Color;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, icon, radius};

use crate::names;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub label: SharedString,
    pub machine: Machine,
    pub reach: Reach,
    /// Whether it says that it has a server for MCP.
    pub has_mcp_server: bool,
}

/// Whether the app is connected to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Online,
    Connecting,
    Offline,
}

/// What kind of machine it is, which decides its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Machine {
    #[default]
    Server,
    Laptop,
    Desktop,
    Mini,
    Workstation,
    Cloud,
    Container,
    Board,
    Terminal,
}

impl Machine {
    /// By the name that a daemon gives it. Paseo draws an unknown one as a server.
    pub fn named(name: &str) -> Self {
        match name.trim() {
            "laptop" => Self::Laptop,
            "desktop" => Self::Desktop,
            "mini" => Self::Mini,
            "workstation" => Self::Workstation,
            "cloud" => Self::Cloud,
            "container" => Self::Container,
            "board" => Self::Board,
            "terminal" => Self::Terminal,
            _ => Self::Server,
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::Server => Icon::Server,
            Self::Laptop => Icon::Laptop,
            Self::Desktop => Icon::Monitor,
            Self::Mini => Icon::Computer,
            Self::Workstation => Icon::PcCase,
            Self::Cloud => Icon::Cloud,
            Self::Container => Icon::Container,
            Self::Board => Icon::Cpu,
            Self::Terminal => Icon::Terminal,
        }
    }
}

/// The icon of a machine, with a dot that tells whether it is connected.
pub(crate) fn status_icon(
    host: &Host,
    behind: Color,
    sizing: Sizing,
    theme: &Theme,
) -> Stateful<gpui::Div> {
    let size = match sizing {
        Sizing::Touch => icon::TOUCH_MD,
        Sizing::Pointer => icon::MD,
    };
    let signals = &theme.colors.signals;
    let color = match host.reach {
        Reach::Online => signals.status_success,
        Reach::Connecting => signals.status_warning,
        Reach::Offline => signals.status_danger,
    };
    let muted = theme.colors.foreground_muted;
    div()
        .named(names::HOST_ICON)
        .relative()
        .flex_none()
        .size(size)
        .child(host.machine.icon().draw(size, sizing).text_color(muted))
        .child(
            div()
                .named(names::HOST_DOT)
                .absolute()
                .right(px(-2.))
                .bottom(px(-2.))
                .size_2()
                .rounded(radius::FULL)
                .border_1()
                .border_color(behind)
                .bg(color),
        )
}
