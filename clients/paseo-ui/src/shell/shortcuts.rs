//! What the shell does when somebody presses a shortcut.

use gpui::{App, AppContext, Context, Window};
use paseo_shortcuts::{Action, Digit};

use super::{Asked, Shell, Stage};
use crate::layout::Overlay;
use crate::sheet::Done;
use crate::shortcuts::{Answers, DIALOG, ShortcutStore, ShortcutsDialog, platform};

impl Answers for Shell {
    fn can_run(&self, action: Action, _: &Window, _: &App) -> bool {
        let is_started = matches!(self.stage, Stage::Started);
        // What is behind a sheet stays as it is.
        let is_free = is_started && self.front.is_none() && self.sheets.is_empty();
        match action {
            Action::ToggleSettings => is_started || self.front.is_some(),
            Action::OpenProject | Action::ToggleSidebar => is_free,
            Action::ToggleSidebars => is_free,
            // There is room for one sheet only.
            Action::ToggleShortcuts => {
                (is_started || self.front.is_some())
                    && (self.sheets.is_empty() || self.lists_keys())
            }
            Action::ToggleExplorer => is_started && self.front.is_none() && self.explorer.is_some(),
            Action::ToggleFocusMode => is_started && self.front.is_none() && self.has_workspace,
            _ => false,
        }
    }

    fn run(
        &mut self,
        action: Action,
        _: Option<Digit>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match action {
            Action::ToggleSettings => cx.emit(Asked::ToggleSettings),
            Action::OpenProject => cx.emit(Asked::AddProject),
            Action::ToggleSidebar => self.toggle_sidebar(window, cx),
            Action::ToggleSidebars => self.toggle_sidebars(window, cx),
            Action::ToggleShortcuts => self.toggle_shortcuts(window, cx),
            Action::ToggleExplorer => self.toggle_explorer(window, cx),
            Action::ToggleFocusMode => self.toggle_focus_mode(cx),
            _ => return false,
        }
        true
    }

    fn pressed(&mut self, action: Action, cx: &mut Context<Self>) {
        if action.is_about_sidebars() && self.intent.focus {
            self.toggle_focus_mode(cx);
        }
    }
}

impl Shell {
    fn lists_keys(&self) -> bool {
        !self.sheets.is_empty() && self.dialog.upgrade().is_some()
    }

    /// Opens the dialog that lists the shortcuts, or closes it.
    pub fn toggle_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lists_keys() {
            // It is there, as one can see.
            let _ = self.dialog.update(cx, |_, cx| cx.emit(Done));
            return;
        }
        let (shortcuts, platform) = (ShortcutStore::of(cx).shortcuts().clone(), platform(cx));
        let dialog = cx.new(|cx| ShortcutsDialog::new(shortcuts, platform, window, cx));
        self.dialog = dialog.downgrade();
        self.open_sheet(DIALOG, dialog, window, cx);
    }

    /// Goes to the main area from wherever the user is: from the settings, or from the sidebar of a
    /// phone.
    pub fn go_to_main(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_front(window, cx);
        if self.intent.overlay != Overlay::None {
            self.cover(Overlay::None, cx);
        }
    }
}
