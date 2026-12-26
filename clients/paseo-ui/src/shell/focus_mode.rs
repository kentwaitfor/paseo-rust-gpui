//! An open workspace can have the whole window, without what is beside and above it.

use gpui::{App, Context, EventEmitter, Window};

use super::Shell;
use crate::layout::Layout;
use crate::storage::Panels;

/// The user wants the focus mode, or does not want it any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusModeSet(pub bool);

impl EventEmitter<FocusModeSet> for Shell {}

impl Shell {
    /// Whether the user wants it, also where nothing of it is to see: outside of a workspace, and in a
    /// window as narrow as a phone.
    pub const fn wants_focus_mode(&self) -> bool {
        self.panels.focus_mode
    }

    /// Tells whether a workspace is open, the only thing that the focus mode is for.
    pub fn show_workspace(&mut self, is_open: bool, cx: &mut Context<Self>) {
        if self.has_workspace != is_open {
            self.has_workspace = is_open;
            self.follow_focus_mode(cx);
        }
    }

    pub fn toggle_focus_mode(&mut self, cx: &mut Context<Self>) {
        let now = Panels {
            focus_mode: !self.panels.focus_mode,
            ..self.panels
        };
        self.keep(now, cx);
        cx.emit(FocusModeSet(self.panels.focus_mode));
        self.follow_focus_mode(cx);
    }

    fn follow_focus_mode(&mut self, cx: &mut Context<Self>) {
        self.intent.focus = self.panels.focus_mode && self.has_workspace;
        cx.notify();
    }

    /// The tabs are at the top of the window then. In place of a workspace that is not there, only the
    /// sidebar is gone.
    pub(super) const fn has_focus_mode(&self, layout: &Layout) -> bool {
        self.intent.focus && self.has_tabs && !layout.compact
    }
}

/// How far the window's own buttons reach into the row of tabs in the focus mode, from the left and
/// from the right.
pub fn buttons_beside_tabs(window: &Window, cx: &App) -> (f32, f32) {
    let shell = window.root::<Shell>().flatten();
    shell.map_or((0., 0.), |shell| shell.read(cx).room(window).buttons_beside)
}
