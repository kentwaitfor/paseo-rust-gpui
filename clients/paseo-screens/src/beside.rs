//! The explorer of the open workspace, and its buttons in the header.

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, Window};
use paseo_ui::layout::Viewport;
use paseo_ui::shell::{Explorer, ExplorerMoved, Shell};

use crate::explorer::{Around, ExplorerPane};
use crate::screens::Screens;

/// What the header has at its end. The button comes with the folder of the workspace.
struct Buttons(Entity<ExplorerPane>);

impl Render for Buttons {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div().children(self.0.read(cx).button(cx).cloned())
    }
}

impl Screens {
    fn explorer(&self) -> Option<&Entity<ExplorerPane>> {
        self.explorers.get(self.selected.as_ref()?)
    }

    pub(crate) fn beside(&self, cx: &App) -> Option<Explorer> {
        let pane = self.explorer()?;
        let own = pane.read(cx);
        Some(Explorer {
            tabs: own.row().clone().into(),
            body: pane.clone().into(),
            is_open: own.left.is_open,
            width: own.left.width,
        })
    }

    pub(crate) fn actions(&self, cx: &mut App) -> Option<AnyView> {
        let pane = self.explorer()?.clone();
        Some(cx.new(|_| Buttons(pane)).into())
    }

    /// Only the open workspace has something to follow.
    pub(crate) fn follow_explorers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = window.viewport_size();
        let is_compact = Viewport::new(size.width.into(), size.height.into()).is_compact();
        let around = Around {
            folder: self.folder(),
            can: self.told.can,
            is_connected: self.told.is_connected,
            archiving: self.archiving(),
        };
        for (key, pane) in &self.explorers {
            if self.selected.as_ref() != Some(key) || !self.is_here() {
                pane.update(cx, |pane, _| pane.rest());
                continue;
            }
            pane.update(cx, |pane, cx| {
                let is_shown = match is_compact {
                    true => self.explorer_covers,
                    false => pane.left.is_open,
                };
                let is_seen = is_shown && can_be_seen(window);
                pane.follow(&around, is_seen, window, cx);
            });
        }
    }

    /// Opens the explorer at a file or folder of the workspace.
    pub(crate) fn show_in_files(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Without the shell there is nothing left to show it in.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_explorer(window, cx));
        if let Some(pane) = self.explorer().cloned() {
            pane.update(cx, |pane, cx| pane.reveal(path, window, cx));
        }
        self.show(window, cx);
    }

    pub(crate) fn hear_explorer(
        &mut self,
        _: &Entity<Shell>,
        moved: &ExplorerMoved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pane = self.explorer().cloned();
        let change = |change: &dyn Fn(&mut paseo_workspaces::Explorer), cx: &mut App| {
            if let Some(pane) = &pane {
                pane.update(cx, |pane, _| change(&mut pane.left));
            }
        };
        match *moved {
            ExplorerMoved::Open(is_open) => change(&|left| left.is_open = is_open, cx),
            ExplorerMoved::Width(width) => change(&|left| left.width = width, cx),
            ExplorerMoved::Over(covers) => self.explorer_covers = covers,
        }
        self.show(window, cx);
    }
}

/// A desktop shows a window also while the user works in another one. A phone shows only one app.
fn can_be_seen(window: &Window) -> bool {
    !cfg!(target_os = "ios") || window.is_window_active()
}
