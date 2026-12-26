//! The host whose pages the list offers.

use gpui::prelude::*;
use gpui::{SharedString, Stateful, div, px};
use paseo_hosts::{Machine, ServerId};
use paseo_ui::color::Color;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, icon, radius};

use crate::host_look::{icon_of, reach_color};
use crate::names;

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

/// Whether the app is connected to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Online,
    Connecting,
    Offline,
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
    let color = reach_color(host.reach, theme);
    let muted = theme.colors.foreground_muted;
    div()
        .named(names::HOST_ICON)
        .relative()
        .flex_none()
        .size(size)
        .child(icon_of(host.machine).draw(size, sizing).text_color(muted))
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
