//! What stands beside the tabs of a workspace: its files and its changes.

/// What a tab of the explorer shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExplorerView {
    Files,
    /// As a tree. The text of the changes has a tab in the main area.
    Changes,
}

impl ExplorerView {
    /// What Paseo calls it.
    pub(crate) const fn kind(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Changes => "changes_tree",
        }
    }

    pub(crate) fn of(kind: &str) -> Option<Self> {
        let all = [Self::Files, Self::Changes];
        all.into_iter().find(|view| view.kind() == kind)
    }
}

/// How the user left it in one workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct Explorer {
    /// From left to right.
    pub views: Vec<ExplorerView>,
    pub selected: Option<ExplorerView>,
    /// Whether it shows in a wide window. In a narrow one it always starts closed.
    pub is_open: bool,
    pub width: f32,
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            views: vec![ExplorerView::Files, ExplorerView::Changes],
            selected: Some(ExplorerView::Changes),
            is_open: false,
            width: Self::WIDTH,
        }
    }
}

impl Explorer {
    /// Until the user drags its edge.
    pub const WIDTH: f32 = 320.;

    /// Goes to one of them. It gets a tab at the end if it has none.
    pub fn select(&mut self, view: ExplorerView) {
        if !self.views.contains(&view) {
            self.views.push(view);
        }
        self.selected = Some(view);
    }
}
