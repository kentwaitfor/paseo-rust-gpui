//! The focus mode: only one pane of the open workspace is to see, and nothing around it.

use gpui::{Context, Entity, Window};
use paseo_ui::shell::{FocusModeSet, Shell};
use paseo_workspaces_view::Extent;

use crate::screens::Screens;

impl Screens {
    /// How much of the open workspace is to see.
    pub(crate) const fn extent(&self) -> Extent {
        match (self.is_compact, self.wants_focus_mode) {
            (true, _) => Extent::Narrow,
            (false, true) => Extent::Focused,
            (false, false) => Extent::All,
        }
    }

    pub(crate) fn toggle_focus_mode(&self, cx: &mut Context<Self>) {
        // Without the shell there is nothing left to show.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.toggle_focus_mode(cx));
    }

    pub(crate) fn hear_focus_mode(
        &mut self,
        _: &Entity<Shell>,
        FocusModeSet(is_wanted): &FocusModeSet,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.wants_focus_mode = *is_wanted;
        self.show(window, cx);
    }
}
