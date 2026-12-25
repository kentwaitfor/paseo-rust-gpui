//! Which buttons the footer of a wide sidebar has, and which of them go into a menu because there is
//! too little room.

use std::rc::Rc;

use gpui::{AnyView, App};

use crate::icon::Icon;
use crate::names::{self, Name};
use crate::shortcut::Shortcut;

/// In the order they have in the footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum FooterAction {
    AddProject,
    Usage,
    Hosts,
    Schedules,
    Archived,
    Help,
    Settings,
}

impl FooterAction {
    const ALL: [Self; 7] = [
        Self::AddProject,
        Self::Usage,
        Self::Hosts,
        Self::Schedules,
        Self::Archived,
        Self::Help,
        Self::Settings,
    ];
    /// The first ones stay the longest.
    const KEPT: [Self; 7] = [
        Self::Settings,
        Self::AddProject,
        Self::Hosts,
        Self::Schedules,
        Self::Archived,
        Self::Usage,
        Self::Help,
    ];

    pub fn name(self) -> Name {
        match self {
            Self::AddProject => names::SIDEBAR_ADD_PROJECT,
            Self::Usage => names::SIDEBAR_USAGE_ICON,
            Self::Hosts => names::SIDEBAR_HOSTS,
            Self::Schedules => names::SIDEBAR_SCHEDULES,
            Self::Archived => names::SIDEBAR_ARCHIVED,
            Self::Help => names::SIDEBAR_HELP,
            Self::Settings => names::SIDEBAR_SETTINGS,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::AddProject => "Add project",
            Self::Usage => "Usage",
            Self::Hosts => "Hosts",
            Self::Schedules => "Schedules",
            Self::Archived => "Archived",
            Self::Help => "Help and support",
            Self::Settings => "Settings",
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::AddProject => Icon::FolderPlus,
            Self::Usage => Icon::CircleGauge,
            Self::Hosts => Icon::Server,
            Self::Schedules => Icon::CalendarClock,
            Self::Archived => Icon::Archive,
            Self::Help => Icon::CircleQuestionMark,
            Self::Settings => Icon::Settings,
        }
    }

    pub fn shortcut(self) -> Option<Shortcut> {
        match self {
            Self::AddProject => Some(Shortcut::same("O")),
            Self::Settings => Some(Shortcut::same(",")),
            Self::Usage | Self::Hosts | Self::Schedules | Self::Archived | Self::Help => None,
        }
    }

    /// These are at the other end, after what is between them.
    pub(crate) fn is_at_end(self) -> bool {
        self >= Self::Help
    }
}

type Show = Rc<dyn Fn(&[FooterAction], &mut App)>;

/// The button of the menu with what finds no room.
#[derive(Clone)]
pub struct Rest {
    pub button: AnyView,
    /// Tells the menu what it has now, before it is drawn.
    pub show: Show,
}

/// What that button is called.
pub const MORE: &str = "More actions";

/// Beside the buttons.
pub(crate) const PADDING: f32 = 8.;
/// Widths that were added up can miss by a little.
const TOLERANCE: f32 = 0.5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Footer {
    pub(crate) shown: Vec<FooterAction>,
    /// In the menu, whose button takes the place of one of them. Empty if there is room for all.
    pub(crate) rest: Vec<FooterAction>,
}

impl Footer {
    /// For buttons of this size in a footer of this width. The usage has a button only if it has no
    /// row above them.
    pub(crate) fn new(width: f32, button: f32, has_usage_row: bool) -> Self {
        let all = FooterAction::ALL.into_iter();
        let all: Vec<_> = all
            .filter(|own| !has_usage_row || *own != FooterAction::Usage)
            .collect();
        // Less than nothing becomes nothing.
        let room = ((width - PADDING * 2. + TOLERANCE) / button).floor() as usize;
        if room >= all.len() {
            return Self {
                shown: all,
                rest: Vec::new(),
            };
        }
        let kept = FooterAction::KEPT.into_iter();
        let kept: Vec<_> = kept
            .filter(|own| all.contains(own))
            .take(room.saturating_sub(1))
            .collect();
        let (shown, rest) = all.into_iter().partition(|own| kept.contains(own));
        Self { shown, rest }
    }
}

#[cfg(test)]
mod tests {
    use super::FooterAction::*;
    use super::*;

    #[test]
    fn what_finds_no_room_goes_into_the_menu() {
        // As measured in the original, whose border takes a point of the sidebar's width.
        for (width, button, has_row, shown, rest) in [
            (
                199.,
                44.,
                false,
                vec![AddProject, Hosts, Settings],
                vec![Usage, Schedules, Archived, Help],
            ),
            (
                199.,
                44.,
                true,
                vec![AddProject, Hosts, Settings],
                vec![Schedules, Archived, Help],
            ),
            (
                279.,
                44.,
                false,
                vec![AddProject, Hosts, Schedules, Settings],
                vec![Usage, Archived, Help],
            ),
            (
                199.,
                28.,
                false,
                vec![AddProject, Hosts, Schedules, Archived, Settings],
                vec![Usage, Help],
            ),
        ] {
            let footer = Footer::new(width, button, has_row);
            assert_eq!(footer, Footer { shown, rest });
        }
    }

    #[test]
    fn there_is_no_menu_if_all_fit() {
        for (width, button, has_row, count) in [
            (325., 44., false, 7),
            (323.5, 44., false, 7),
            (219., 28., false, 7),
            (199., 28., true, 6),
        ] {
            let footer = Footer::new(width, button, has_row);
            assert_eq!((footer.shown.len(), footer.rest.len()), (count, 0));
        }
        let narrow = Footer::new(10., 44., false);
        assert_eq!((narrow.shown.len(), narrow.rest.len()), (0, 7));
    }
}
