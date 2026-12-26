//! When a shortcut works.

/// What the app runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub is_mac: bool,
    /// Not in a browser, which has shortcuts of its own.
    pub is_desktop: bool,
}

/// What has the focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Terminal,
    MessageInput,
    CommandCenter,
    /// Any other text that can be written in.
    Editable,
    Browser,
    Other,
}

impl Focus {
    pub const ALL: [Self; 6] = [
        Self::Terminal,
        Self::MessageInput,
        Self::CommandCenter,
        Self::Editable,
        Self::Browser,
        Self::Other,
    ];

    const fn takes_text(self) -> bool {
        matches!(self, Self::MessageInput | Self::Editable)
    }
}

/// What is there when a key is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Situation {
    pub platform: Platform,
    pub focus: Focus,
    pub has_command_center: bool,
}

/// What has to be so. `None` and an empty list ask for nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct When {
    mac: Option<bool>,
    desktop: Option<bool>,
    not_in_command_center: bool,
    not_in_text: bool,
    not_in_terminal: bool,
    focus: &'static [Focus],
}

pub(crate) const ANY: When = When {
    mac: None,
    desktop: None,
    not_in_command_center: false,
    not_in_text: false,
    not_in_terminal: false,
    focus: &[],
};
pub(crate) const MAC: When = When {
    mac: Some(true),
    ..ANY
};
pub(crate) const OTHERS: When = When {
    mac: Some(false),
    ..ANY
};

impl When {
    pub const fn desktop(self) -> Self {
        Self {
            desktop: Some(true),
            ..self
        }
    }

    pub const fn web(self) -> Self {
        Self {
            desktop: Some(false),
            ..self
        }
    }

    pub const fn beside_command_center(self) -> Self {
        Self {
            not_in_command_center: true,
            ..self
        }
    }

    pub const fn beside_text(self) -> Self {
        Self {
            not_in_text: true,
            ..self
        }
    }

    pub const fn also_in_text(self) -> Self {
        Self {
            not_in_text: false,
            ..self
        }
    }

    pub const fn beside_terminal(self) -> Self {
        Self {
            not_in_terminal: true,
            ..self
        }
    }

    pub const fn focus(self, focus: &'static [Focus]) -> Self {
        Self { focus, ..self }
    }

    pub fn is_on(&self, platform: Platform) -> bool {
        self.mac.is_none_or(|mac| mac == platform.is_mac)
            && self.desktop.is_none_or(|it| it == platform.is_desktop)
    }

    /// Whether it does not work where the person writes.
    pub const fn is_beside_text(&self) -> bool {
        self.not_in_text
    }

    fn allows(&self, focus: Focus) -> bool {
        !(self.not_in_text && focus.takes_text()
            || self.not_in_terminal && focus == Focus::Terminal
            || !self.focus.is_empty() && !self.focus.contains(&focus))
    }

    pub fn holds(&self, now: &Situation) -> bool {
        self.is_on(now.platform)
            && !(self.not_in_command_center && now.has_command_center)
            && self.allows(now.focus)
    }

    /// Whether there is anything that can have the focus then.
    pub fn can_hold(&self) -> bool {
        Focus::ALL.into_iter().any(|focus| self.allows(focus))
    }

    /// Whether both can hold at once, on a platform that both are for.
    pub fn meets(&self, other: &Self) -> bool {
        let both = |focus| self.allows(focus) && other.allows(focus);
        Focus::ALL.into_iter().any(both)
    }
}
