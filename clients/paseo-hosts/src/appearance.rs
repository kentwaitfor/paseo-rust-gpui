//! How a host looks in lists. It is kept on this device only.

use serde::{Deserialize, Serialize};

use crate::javascript::trim;

/// The color of its icon and badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Color {
    None,
    Violet,
    Sky,
    Emerald,
    Orange,
    Pink,
    Indigo,
    Teal,
    Red,
    Amber,
    Blue,
}

impl Color {
    /// In the order of Paseo's menu.
    pub const ALL: [Self; 11] = [
        Self::None,
        Self::Violet,
        Self::Sky,
        Self::Emerald,
        Self::Orange,
        Self::Pink,
        Self::Indigo,
        Self::Teal,
        Self::Red,
        Self::Amber,
        Self::Blue,
    ];
}

/// The kind of machine that its icon shows.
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
    /// In the order of Paseo's menu.
    pub const ALL: [Self; 9] = [
        Self::Server,
        Self::Laptop,
        Self::Desktop,
        Self::Mini,
        Self::Workstation,
        Self::Cloud,
        Self::Container,
        Self::Board,
        Self::Terminal,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Server => "server",
            Self::Laptop => "laptop",
            Self::Desktop => "desktop",
            Self::Mini => "mini",
            Self::Workstation => "workstation",
            Self::Cloud => "cloud",
            Self::Container => "container",
            Self::Board => "board",
            Self::Terminal => "terminal",
        }
    }

    /// `None` for one that only another version knows.
    pub fn read(text: &str) -> Option<Self> {
        let text = trim(text);
        Self::ALL.into_iter().find(|it| it.as_str() == text)
    }
}

/// What the sidebar shows of a host beside its workspaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Badge {
    Name,
    Icon,
    Hidden,
}

impl Badge {
    pub const ALL: [Self; 3] = [Self::Name, Self::Icon, Self::Hidden];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Appearance {
    pub(crate) color: Color,
    /// Whatever another version wrote stays there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) icon: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(crate) badge_display: Option<Badge>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            color: Color::None,
            icon: None,
            badge_display: None,
        }
    }
}

impl Appearance {
    pub const fn color(&self) -> Color {
        self.color
    }

    /// The one that the user chose.
    pub fn machine(&self) -> Option<Machine> {
        self.icon.as_deref().and_then(Machine::read)
    }

    /// The one to show, if the daemon says that it runs on a `detected` one.
    pub fn machine_or(&self, detected: Option<&str>) -> Machine {
        let detected = || detected.and_then(Machine::read);
        self.machine().or_else(detected).unwrap_or_default()
    }

    /// Untouched, only the hosts elsewhere have a badge.
    pub fn badge(&self, is_local: bool) -> Badge {
        let usual = if is_local { Badge::Hidden } else { Badge::Name };
        self.badge_display.unwrap_or(usual)
    }

    pub(crate) fn change(&mut self, look: Look) {
        match look {
            Look::Color(color) => self.color = color,
            Look::Machine(machine) => self.icon = machine.map(|it| it.as_str().into()),
            Look::Badge(badge) => self.badge_display = Some(badge),
        }
    }
}

/// A choice about how a host looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Color(Color),
    /// `None` shows what the daemon says.
    Machine(Option<Machine>),
    Badge(Badge),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_machine_goes_before_the_detected_one() {
        let mut looks = Appearance::default();
        assert_eq!(looks.machine_or(None), Machine::Server);
        assert_eq!(looks.machine_or(Some(" laptop ")), Machine::Laptop);
        assert_eq!(looks.machine_or(Some("newer")), Machine::Server);
        looks.change(Look::Machine(Some(Machine::Cloud)));
        assert_eq!(looks.machine_or(Some("laptop")), Machine::Cloud);
        // One that a newer version wrote.
        looks.icon = Some("newer".into());
        assert_eq!(looks.machine(), None);
        assert_eq!(looks.machine_or(Some("laptop")), Machine::Laptop);
    }

    #[test]
    fn only_a_host_elsewhere_has_a_badge_at_first() {
        let mut looks = Appearance::default();
        assert_eq!(looks.badge(true), Badge::Hidden);
        assert_eq!(looks.badge(false), Badge::Name);
        looks.change(Look::Badge(Badge::Icon));
        assert_eq!(looks.badge(true), Badge::Icon);
    }
}
