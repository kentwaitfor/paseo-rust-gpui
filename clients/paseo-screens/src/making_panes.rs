//! What the user does with the panes of the open workspace.

use gpui::{Context, Window};
use paseo_ui::shell::Asked;
use paseo_workspaces::Side;
use paseo_workspaces_view::PaneKey;

use crate::screens::Screens;

impl Screens {
    /// Puts a pane with a new tab beside the one with the focus.
    pub(crate) fn split(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tabs) = self.open_tabs() {
            let pane = tabs.paned().panes().focused().clone();
            tabs.split(&pane, side);
        }
        self.show(window, cx);
    }

    pub(crate) fn press_pane_key(
        &mut self,
        key: PaneKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match key {
            PaneKey::Split(side) => return self.split(side, window, cx),
            PaneKey::Close => return self.close_pane(window, cx),
            PaneKey::Focus(side) => self.open_tabs().map(|tabs| tabs.focus_beside(side)),
            PaneKey::MoveTab(side) => self.open_tabs().map(|tabs| tabs.move_beside(side)),
        };
        self.show(window, cx);
    }

    /// What changed in the open workspace, in the pane with the focus. As in the original, each time in
    /// another tab.
    pub(crate) fn show_changes_here(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tabs) = self.open_tabs() {
            let pane = tabs.paned().panes().focused().clone();
            let changes = tabs.new_changes();
            tabs.go_to_in(&pane, &changes);
        }
        self.show(window, cx);
    }

    /// Opens the settings where the user changes the terminal profiles.
    pub(crate) fn edit_profiles(&self, cx: &mut Context<Self>) {
        // Without the shell there is nothing left to show them in.
        let _ = self
            .shell
            .update(cx, |_, cx| cx.emit(Asked::TerminalProfiles));
    }
}
