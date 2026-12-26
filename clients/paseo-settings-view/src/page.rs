//! The pages of the settings, in Paseo's order.

use paseo_ui::icon::Icon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// About this app on this device.
    App(AppPage),
    /// About the host that the list names.
    Host(HostPage),
}

impl Page {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::App(page) => page.label(),
            Self::Host(page) => page.label(),
        }
    }
}

macro_rules! pages {
    ($name:ident { $($page:ident = $id:literal, $label:literal, $icon:ident;)+ }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($page,)+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$page,)+];

            pub const fn id(self) -> &'static str {
                match self {
                    $(Self::$page => $id,)+
                }
            }

            pub(crate) const fn label(self) -> &'static str {
                match self {
                    $(Self::$page => $label,)+
                }
            }

            pub(crate) const fn icon(self) -> Icon {
                match self {
                    $(Self::$page => Icon::$icon,)+
                }
            }
        }
    };
}

pages! {
    AppPage {
        General = "general", "General", Settings;
        Hosts = "hosts", "Hosts", Laptop;
        Appearance = "appearance", "Appearance", Palette;
        Sidebar = "sidebar", "Sidebar", PanelLeft;
        Chat = "chat", "Chat & panes", MessageSquare;
        Shortcuts = "shortcuts", "Shortcuts", Keyboard;
        Notifications = "notifications", "Notifications", Bell;
        About = "about", "About", Info;
    }
}

pages! {
    HostPage {
        Providers = "providers", "Providers", Boxes;
        AgentProfiles = "agent-profiles", "Agent profiles", Layers;
        Tools = "tools", "Tools & prompts", Sparkles;
        Projects = "projects", "Projects", FolderOpen;
        Workspaces = "workspaces", "Workspaces", FolderGit2;
        Voice = "voice", "Voice", Mic;
        Usage = "usage", "Usage", CircleGauge;
        Terminals = "terminals", "Terminals", SquareTerminal;
        Plugins = "plugins", "Plugins", Blocks;
        Devices = "devices", "Devices", Smartphone;
        McpServer = "mcp-server", "MCP Server", Cable;
        Daemon = "daemon", "Daemon", Server;
    }
}
