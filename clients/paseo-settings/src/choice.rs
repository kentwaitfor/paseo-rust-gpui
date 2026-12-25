//! Choices between a few names.

use serde_json::{Value, json};

/// Something that is kept as one of a few texts.
macro_rules! choice {
    ($(#[$about:meta])* $name:ident { $($(#[$note:meta])* $option:ident = $text:literal,)+ }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name {
            $($(#[$note])* $option,)+
        }

        impl $name {
            /// In the order in which Paseo offers them.
            pub const ALL: &[Self] = &[$(Self::$option,)+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$option => $text,)+
                }
            }

            pub(crate) fn read(value: &Value) -> Option<Self> {
                let text = value.as_str()?;
                Self::ALL.iter().copied().find(|option| option.as_str() == text)
            }
        }
    };
}

choice! {
    ThemeChoice {
        Light = "light",
        Dark = "dark",
        /// Light or dark, as the system is.
        Auto = "auto",
        Zinc = "zinc",
        Midnight = "midnight",
        Claude = "claude",
        Ghostty = "ghostty",
        Nikus = "nikus",
        PureBlack = "pureBlack",
        /// One that a plugin brings.
        Plugin = "plugin",
    }
}

impl ThemeChoice {
    /// The one that the shortcut brings. After the last one comes the first, and so it does after one
    /// of a plugin.
    pub fn next(self) -> Self {
        let own = Self::ALL.iter().filter(|theme| **theme != Self::Plugin);
        let mut after = own.clone().skip_while(|theme| **theme != self).skip(1);
        after.next().or(own.clone().next()).copied().unwrap_or(self)
    }
}

choice! {
    /// What sending does while the agent works.
    SendBehavior {
        Interrupt = "interrupt",
        Steer = "steer",
        Queue = "queue",
    }
}

choice! {
    SendShortcut {
        Enter = "enter",
        /// With Cmd on a Mac, and with Ctrl elsewhere.
        ModEnter = "mod-enter",
    }
}

choice! {
    /// Where the address of a workspace's service opens.
    ServiceUrls {
        Ask = "ask",
        InApp = "in-app",
        External = "external",
    }
}

choice! {
    /// How much of an agent's work the chat shows between a prompt and its reply.
    ChatDisplay {
        Full = "full",
        CollapseToolCalls = "collapseToolCalls",
        CollapseTurns = "collapseTurns",
    }
}

choice! {
    /// What a workspace is called in the sidebar.
    TitleSource {
        Title = "title",
        Branch = "branch",
    }
}

choice! {
    /// What a workspace's row shows to the right of its title.
    Trailing {
        Diff = "diff",
        Timestamp = "timestamp",
        None = "none",
    }
}

choice! {
    PullRequestPlace {
        Main = "main",
        Side = "side",
        Explorer = "explorer",
    }
}

choice! {
    /// The colors of code.
    SyntaxTheme {
        GitHub = "github",
        Catppuccin = "catppuccin",
        Dracula = "dracula",
        TokyoNight = "tokyo-night",
        One = "one",
        Nord = "nord",
        Gruvbox = "gruvbox",
        Solarized = "solarized",
    }
}

choice! {
    /// How wide the chat gets, as the settings offer it.
    Width {
        Default = "default",
        Wide = "wide",
        Full = "full",
    }
}

/// How wide the chat gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentWidth {
    Chosen(Width),
    /// In pixels, from a Paseo that had no names for it.
    Pixels(u32),
}

impl ContentWidth {
    /// In pixels, or nothing for all the space there is.
    pub const fn most(self) -> Option<u32> {
        match self {
            Self::Chosen(Width::Default) => Some(820),
            Self::Chosen(Width::Wide) => Some(1200),
            Self::Chosen(Width::Full) => None,
            Self::Pixels(width) => Some(width),
        }
    }

    pub(crate) fn to_value(self) -> Value {
        match self {
            Self::Chosen(width) => json!(width.as_str()),
            Self::Pixels(width) => json!(width),
        }
    }
}
