//! The list of all shortcuts that people see.

use std::borrow::Cow;

use crate::action::Action;
use crate::key::Keys;
use crate::shortcuts::{Shortcut, Shortcuts};
use crate::when::Platform;

type Listed = (
    &'static str,
    &'static str,
    &'static [(Action, &'static str)],
);

/// What people look for most often is first.
const SECTIONS: [Listed; 5] = [
    (
        "general",
        "General",
        &[
            (Action::ToggleCommandCenter, "Toggle command center"),
            (Action::SearchFiles, "Search files"),
            (Action::ShowArchived, "Show archived"),
            (Action::ToggleShortcuts, "Show keyboard shortcuts"),
            (Action::ToggleSettings, "Toggle settings"),
            (Action::NextTheme, "Cycle theme"),
        ],
    ),
    (
        "workspaces",
        "Projects & Workspaces",
        &[
            (Action::OpenProject, "Open project"),
            (Action::NewWorkspace, "New workspace"),
            (Action::SwitchWorkspace, "Switch recent workspace"),
            (
                Action::SwitchWorkspaceBack,
                "Switch recent workspace (reverse)",
            ),
            (Action::JumpToWorkspace, "Jump to workspace"),
            (Action::PreviousWorkspace, "Previous workspace"),
            (Action::NextWorkspace, "Next workspace"),
            (Action::PinWorkspace, "Pin chat"),
            (Action::ArchiveWorkspace, "Archive workspace"),
            (Action::UndoArchiveWorkspace, "Undo archive workspace"),
        ],
    ),
    (
        "tabs-panes",
        "Tabs & Panes",
        &[
            (Action::NewTab, "New tab"),
            (Action::NewAgent, "New agent"),
            (Action::NewTerminal, "New terminal"),
            (Action::NewBrowser, "New browser"),
            (Action::ShowChanges, "Changes"),
            (Action::ShowFiles, "Files"),
            (Action::CloseTab, "Close current tab"),
            (Action::ReopenTab, "Reopen closed tab"),
            (Action::JumpToTab, "Jump to tab"),
            (Action::PreviousTab, "Previous tab"),
            (Action::NextTab, "Next tab"),
            (Action::SplitRight, "Split pane right"),
            (Action::SplitDown, "Split pane down"),
            (Action::FocusLeft, "Focus pane left"),
            (Action::FocusRight, "Focus pane right"),
            (Action::FocusUp, "Focus pane up"),
            (Action::FocusDown, "Focus pane down"),
            (Action::MoveTabLeft, "Move tab left"),
            (Action::MoveTabRight, "Move tab right"),
            (Action::MoveTabUp, "Move tab up"),
            (Action::MoveTabDown, "Move tab down"),
            (Action::ClosePane, "Close pane"),
        ],
    ),
    (
        "layout",
        "Layout",
        &[
            (Action::ToggleSidebar, "Toggle left sidebar"),
            (Action::ToggleExplorer, "Toggle Explorer sidebar"),
            (Action::ToggleSidebars, "Toggle both sidebars"),
            (Action::ToggleFocusMode, "Toggle focus mode"),
        ],
    ),
    (
        "agent-input",
        "Agent Input",
        &[
            (Action::FocusMessage, "Focus message input"),
            (Action::ToggleModels, "Toggle model picker"),
            (Action::NextEffort, "Cycle effort"),
            (Action::NextMode, "Cycle agent mode"),
            (Action::ToggleVoice, "Toggle voice mode"),
            (Action::ToggleDictation, "Start/stop dictation"),
            (Action::InterruptAgent, "Interrupt agent"),
            (Action::ToggleMute, "Mute/unmute voice mode"),
        ],
    ),
];

impl Action {
    /// How people read it.
    pub fn label(self) -> &'static str {
        let mut all = SECTIONS.iter().flat_map(|(_, _, actions)| *actions);
        let known = all.find(|(action, _)| *action == self);
        // The one that is in no section.
        known.map_or("Confirm dictation", |(_, label)| label)
    }
}

/// About [`Action::ToggleShortcuts`].
const NOTE: &str = "Available when focus is not in a text field or terminal.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<'a> {
    pub id: &'static str,
    pub title: &'static str,
    pub rows: Vec<Row<'a>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row<'a> {
    pub label: &'static str,
    pub note: Option<&'static str>,
    pub shortcut: &'a Shortcut,
    /// The action has another row above this one.
    is_another: bool,
}

impl Row<'_> {
    pub fn id(&self) -> Cow<'static, str> {
        let action = self.shortcut.action.id();
        match self.is_another {
            true => format!("{action}#{}", self.shortcut.id.as_str()).into(),
            false => action.into(),
        }
    }

    fn is_about(&self, wanted: &str, is_mac: bool) -> bool {
        let keys = self.shortcut.keys.as_ref();
        let keys = keys.map(|keys: &Keys| keys.searched(is_mac));
        let parts = [Some(self.label), self.note, keys.as_deref()];
        let text = parts.into_iter().flatten().collect::<Vec<_>>().join(" ");
        text.to_lowercase().contains(wanted)
    }
}

impl Shortcuts {
    /// The shortcuts that there are on a platform, or those of them that somebody looks for.
    pub fn sections(&self, platform: Platform, wanted: &str) -> Vec<Section<'_>> {
        let wanted = wanted.trim().to_lowercase();
        let sections = SECTIONS.into_iter().filter_map(|(id, title, actions)| {
            let mut rows = Vec::new();
            for (action, label) in actions {
                let does = |it: &&Shortcut| it.action == *action && it.is_on(platform);
                let shortcuts = self.all().iter().filter(does).enumerate();
                rows.extend(shortcuts.map(|(at, shortcut)| Row {
                    label,
                    note: (*action == Action::ToggleShortcuts).then_some(NOTE),
                    shortcut,
                    is_another: at > 0,
                }));
            }
            if !title.to_lowercase().contains(&wanted) {
                rows.retain(|row| row.is_about(&wanted, platform.is_mac));
            }
            (!rows.is_empty()).then_some(Section { id, title, rows })
        });
        sections.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_end_of_a_dictation_is_in_no_section() {
        for shortcut in crate::Shortcuts::new(crate::Changes::default()).all() {
            let mut listed = SECTIONS.iter().flat_map(|(_, _, actions)| *actions);
            let is_listed = listed.any(|(action, _)| *action == shortcut.action);
            assert_eq!(is_listed, shortcut.action != Action::ConfirmDictation);
        }
    }
}
