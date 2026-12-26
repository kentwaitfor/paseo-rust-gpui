//! The host whose pages the list offers.

use gpui::{Div, SharedString, Stateful};
use paseo_hosts::{Machine, ServerId};
use paseo_ui::color::Color;
pub use paseo_ui::host_icon::Reach;
use paseo_ui::host_icon::host_icon;
use paseo_ui::layout::Sizing;
use paseo_ui::theme::{Theme, icon};

use crate::host_look::icon_of;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub id: ServerId,
    pub label: SharedString,
    pub machine: Machine,
    pub reach: Reach,
    /// Whether it says that it has a server for MCP.
    pub has_mcp_server: bool,
    /// Whether it can install the skills that come with Paseo.
    pub has_skills: bool,
    /// Whether it keeps agent profiles.
    pub keeps_profiles: bool,
    /// Whether its terminals go on while it restarts.
    pub keeps_terminals: bool,
    pub updates: Updates,
}

/// How a daemon of another version than the app gets the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Updates {
    /// It has that version, or can't be updated from here.
    No,
    ByItself,
    /// Paseo's desktop app brought it, and brings the next one too.
    ByDesktopApp,
}

/// The icon of a machine, with a dot that tells whether it is connected.
pub(crate) fn status_icon(
    host: &Host,
    behind: Color,
    sizing: Sizing,
    theme: &Theme,
) -> Stateful<Div> {
    let size = match sizing {
        Sizing::Touch => icon::TOUCH_MD,
        Sizing::Pointer => icon::MD,
    };
    let dot = host.reach.corner_dot(behind, theme);
    host_icon(icon_of(host.machine), dot, size, sizing, theme)
}
