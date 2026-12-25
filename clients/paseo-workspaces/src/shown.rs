//! What the row of a workspace tells about it, as the user chose.

use std::collections::BTreeSet;

use crate::change::{ChangeRequest, Checks};
use crate::labels::Label;
use crate::list::Row;
use crate::workspace::{Service, Workspace};

/// What a row can show besides the title. Each is on or off by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowItem {
    Branch,
    Project,
    /// Only if there are workspaces of several daemons.
    Host,
    Change,
    Service,
    Labels,
    Waiting,
    Heartbeats,
}

impl RowItem {
    /// In the order of the menu.
    pub const ALL: [Self; 8] = [
        Self::Branch,
        Self::Project,
        Self::Host,
        Self::Change,
        Self::Service,
        Self::Labels,
        Self::Waiting,
        Self::Heartbeats,
    ];

    /// As the original writes it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Branch => "branch",
            Self::Project => "project",
            Self::Host => "host",
            Self::Change => "changeRequest",
            Self::Service => "services",
            Self::Labels => "labels",
            Self::Waiting => "waitingCount",
            Self::Heartbeats => "heartbeats",
        }
    }

    const fn is_shown_at_first(self) -> bool {
        !matches!(self, Self::Branch | Self::Project)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowItems(BTreeSet<RowItem>);

impl Default for RowItems {
    fn default() -> Self {
        let all = RowItem::ALL.into_iter();
        Self(all.filter(|item| item.is_shown_at_first()).collect())
    }
}

impl RowItems {
    pub fn has(&self, item: RowItem) -> bool {
        self.0.contains(&item)
    }

    pub fn toggle(&mut self, item: RowItem) {
        if !self.0.remove(&item) {
            self.0.insert(item);
        }
    }
}

/// How much of the checks of a pull request a row shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChecksDisplay {
    #[default]
    IconAndText,
    Icon,
    None,
}

impl ChecksDisplay {
    pub const ALL: [Self; 3] = [Self::IconAndText, Self::Icon, Self::None];

    /// As the original writes it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::IconAndText => "iconAndText",
            Self::Icon => "icon",
            Self::None => "none",
        }
    }
}

/// What a workspace is called in its row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TitleSource {
    #[default]
    Title,
    /// One without a branch keeps its title.
    Branch,
}

impl TitleSource {
    pub const ALL: [Self; 2] = [Self::Title, Self::Branch];

    /// As the original writes it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Branch => "branch",
        }
    }
}

/// What stands at the end of the line of the title.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Trailing {
    /// How many lines changed.
    Diff,
    #[default]
    Time,
    None,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shown {
    pub title: TitleSource,
    pub items: RowItems,
    pub checks: ChecksDisplay,
    pub trailing: Trailing,
}

/// One thing that the user chooses for the rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Show {
    Title(TitleSource),
    /// Shows it, or no longer.
    Item(RowItem),
    Checks(ChecksDisplay),
    /// There is room for one. The same again takes it away.
    Trailing(Trailing),
}

/// A part of the line below the title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail<'a> {
    Branch(&'a str),
    Project(&'a str),
    Change(&'a ChangeRequest),
    Checks { checks: Checks, has_text: bool },
    Service(&'a Service),
    Labels(&'a [Label]),
}

impl Shown {
    pub fn apply(&mut self, choice: Show) {
        match choice {
            Show::Title(title) => self.title = title,
            Show::Item(item) => self.items.toggle(item),
            Show::Checks(checks) => self.checks = checks,
            Show::Trailing(own) if self.trailing == own => self.trailing = Trailing::None,
            Show::Trailing(own) => self.trailing = own,
        }
    }

    pub fn title<'a>(&self, own: &'a Workspace) -> &'a str {
        match (self.title, &own.branch) {
            (TitleSource::Branch, Some(branch)) => branch,
            _ => &own.name,
        }
    }

    /// From left to right.
    pub fn details<'a>(&self, row: &'a Row) -> Vec<Detail<'a>> {
        let own = &*row.workspace;
        let has = |item| self.items.has(item);
        let change = own.change.as_ref();
        // They show also without their pull request.
        let checks = change.and_then(|change| change.checks);
        let all = [
            own.branch
                .as_deref()
                .filter(|_| has(RowItem::Branch))
                .map(Detail::Branch),
            row.project
                .as_deref()
                .filter(|_| has(RowItem::Project))
                .map(Detail::Project),
            change.filter(|_| has(RowItem::Change)).map(Detail::Change),
            checks
                .filter(|_| self.checks != ChecksDisplay::None)
                .map(|checks| Detail::Checks {
                    checks,
                    has_text: self.checks == ChecksDisplay::IconAndText,
                }),
            own.service
                .as_ref()
                .filter(|_| has(RowItem::Service))
                .map(Detail::Service),
            (has(RowItem::Labels) && !own.labels.is_empty()).then_some(Detail::Labels(&own.labels)),
        ];
        all.into_iter().flatten().collect()
    }
}
