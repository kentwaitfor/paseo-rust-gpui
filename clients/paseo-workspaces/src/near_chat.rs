//! The chat to which something from beside it goes.

use crate::paned_tabs::PanedTabs;
use crate::tabs::Subject;

const fn is_chat(subject: &Subject) -> bool {
    matches!(subject, Subject::Agent(_) | Subject::Draft(_))
}

impl PanedTabs {
    /// The chat in the pane with the focus, or the one from which the tab there was opened, or the
    /// first one that is to see in any pane.
    pub fn near_chat(&self) -> Option<&Subject> {
        let shown = self.selected();
        let parent = shown.and_then(|shown| self.parent_of(shown));
        let panes = self.panes().root().panes().into_iter();
        let seen = panes.filter_map(|pane| self.selected_in(pane));
        let mut all = shown.into_iter().chain(parent).chain(seen);
        all.find(|subject| is_chat(subject))
    }
}
