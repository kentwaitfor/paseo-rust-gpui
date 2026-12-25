/// What the command center looks through. The Tab key walks them in this order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    All,
    Workspaces,
    Archived,
    Actions,
}

/// To another tab, or to another row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Next,
    Previous,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::All, Self::Workspaces, Self::Archived, Self::Actions];

    /// Behind the last one comes the first.
    #[must_use]
    pub fn beside(self, step: Move) -> Self {
        Self::ALL[step.from(self as usize, Self::ALL.len())]
    }
}

impl Move {
    pub(crate) const fn from(self, index: usize, count: usize) -> usize {
        match self {
            Self::Next => (index + 1) % count,
            Self::Previous => (index + count - 1) % count,
        }
    }
}
