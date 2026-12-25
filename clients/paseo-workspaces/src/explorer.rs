//! What stands beside the tabs of a workspace: its files and its changes.

/// What a tab of the explorer shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExplorerView {
    Files,
    /// As a tree. The text of the changes has a tab in the main area.
    Changes,
    /// What the pull request of the branch says.
    PullRequest,
}

impl ExplorerView {
    /// What Paseo calls it.
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Changes => "changes_tree",
            Self::PullRequest => "pull_request",
        }
    }

    pub(crate) fn of(kind: &str) -> Option<Self> {
        let all = [Self::Files, Self::Changes, Self::PullRequest];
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
    /// The pull request got its tab once. If the user closes it, it does not come back by itself.
    pub had_request: bool,
}

impl Default for Explorer {
    fn default() -> Self {
        Self {
            views: vec![ExplorerView::Files, ExplorerView::Changes],
            selected: Some(ExplorerView::Changes),
            is_open: false,
            width: Self::WIDTH,
            had_request: false,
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

    /// There is a pull request. Its tab comes after the changes, and the user stays where they are.
    /// False if nothing is different now.
    pub fn found_request(&mut self) -> bool {
        if self.had_request {
            return false;
        }
        self.had_request = true;
        let view = ExplorerView::PullRequest;
        if !self.views.contains(&view) {
            let changes = |view: &ExplorerView| *view == ExplorerView::Changes;
            let after = self.views.iter().position(changes);
            let place = after.map_or(self.views.len(), |at| at + 1);
            self.views.insert(place, view);
        }
        true
    }
}
