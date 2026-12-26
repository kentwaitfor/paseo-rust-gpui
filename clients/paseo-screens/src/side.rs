//! What opens in a pane at the side instead of the one where the user is.

use gpui::Context;
use paseo_workspaces::{OpensIn, OpensRequest, Subject, Wish};

use crate::screens::Screens;

/// The user chooses this for each kind of thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Beside {
    /// Those that the user picks in the explorer.
    pub explorer_files: bool,
    /// All changes, and files that the user picks in the list of them.
    pub changes: bool,
    /// Those that a chat mentions.
    pub chat_files: bool,
    /// Those that the user opens from the text of the changes.
    pub changed_files: bool,
    /// What an agent started.
    pub subagents: bool,
    pub pull_request: OpensRequest,
}

const fn place(is_beside: bool) -> OpensIn {
    match is_beside {
        true => OpensIn::Side,
        false => OpensIn::Main,
    }
}

impl Screens {
    /// Whether this window has room for panes.
    pub(crate) const fn has_panes(&self) -> bool {
        !self.is_compact && !cfg!(target_os = "ios")
    }

    /// Where this opens, by what the user chose for it.
    pub(crate) fn opens_in(&self, chosen: impl Fn(&Beside) -> bool) -> OpensIn {
        place(self.has_panes() && chosen(&self.reading.beside))
    }

    /// Where the pull request opens.
    pub(crate) fn request_opens_in(&self) -> OpensRequest {
        match self.has_panes() {
            true => self.reading.beside.pull_request,
            false => OpensRequest::Explorer,
        }
    }

    /// Goes to something in the open workspace that the user picked in a list or among the changes.
    pub(crate) fn look_at(&mut self, place: OpensIn, wish: &Wish, cx: &mut Context<Self>) {
        let (files, open) = (&self.files, self.selected.clone());
        let tabs = open.as_ref().and_then(|key| self.tabs.get_mut(key));
        let Some((tabs, key)) = tabs.zip(open.as_ref()) else {
            return;
        };
        match (self.is_compact, wish) {
            (true, Wish::File(file)) => tabs.go_to_file_in_narrow(file, None),
            _ => tabs.look_in(place, wish, |path| {
                let pane = files.get(&(key.clone(), path.to_owned()));
                pane.is_none_or(|pane| !pane.read(cx).is_modified(cx))
            }),
        }
        // Without the shell there is nothing left that is covered.
        let _ = self.shell.update(cx, |shell, cx| shell.uncover(cx));
        self.show_soon(cx);
    }

    /// Goes to something in the open workspace at the side, also if it is open elsewhere.
    pub(crate) fn open_at_side(
        &mut self,
        wish: &Wish,
        from: Option<&Subject>,
        cx: &mut Context<Self>,
    ) {
        if let Some(tabs) = self.open_tabs() {
            tabs.open_beside(wish, from);
        }
        self.show_soon(cx);
    }
}
