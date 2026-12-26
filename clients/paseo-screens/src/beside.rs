//! The explorer of the open workspace, and its buttons in the header.

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, Window};
use paseo_changes_view::{GitButton, Recipient};
use paseo_editors_view::OpenButton;
use paseo_files::Target;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Viewport;
use paseo_ui::shell::{Explorer, ExplorerMoved, Shell};
use paseo_workspaces::{ExplorerView, Subject, Tab, Tabs, WantedFile, Wish, WorkspaceKey};

use crate::download::download;
use crate::explorer::{Around, ExplorerPane, From, Seen, Wanted};
use crate::screens::Screens;

/// What the header has at its end. The button comes with the folder of the workspace.
struct Buttons(Entity<OpenButton>, Entity<ExplorerPane>);

impl Render for Buttons {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
            .flex()
            .items_center()
            .map(|row| match is_compact(window) {
                true => row.gap_1(),
                false => row.gap_2(),
            })
            .child(self.0.clone())
            .children(self.1.read(cx).button(cx).cloned())
    }
}

impl Screens {
    /// None beside the page of a workspace that is not there.
    pub(crate) fn explorer(&self) -> Option<&Entity<ExplorerPane>> {
        let open = self.selected.as_ref().filter(|_| self.away.is_none())?;
        self.explorers.get(open)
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
        let open = self.elsewhere.button.clone();
        Some(cx.new(|_| Buttons(open, pane)).into())
    }

    /// Only the open workspace has something to follow.
    pub(crate) fn follow_explorers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_compact = is_compact(window);
        let near = self.near(cx);
        let seen = self.seen_tabs();
        let has_focus_mode = self.wants_focus_mode;
        let around = Around {
            clock: &self.clock,
            folder: self.folder(),
            can: self.told().can,
            is_connected: self.told().is_connected,
            archiving: self.archiving(),
            tabs: self
                .shown_tabs()
                .into_iter()
                .flat_map(Tabs::alive)
                .collect(),
            shown: seen.iter().map(|tab| &tab.subject).collect(),
            changed: self.shown_tabs().map(Tabs::changed_files),
            agents: self.recipients(),
            near,
        };
        for (key, pane) in &self.explorers {
            let is_open = self.selected.as_ref() == Some(key) && self.away.is_none();
            if !is_open || !self.is_here() {
                pane.update(cx, |pane, cx| pane.rest(cx));
                continue;
            }
            pane.update(cx, |pane, cx| {
                let is_shown = match is_compact {
                    true => self.explorer_covers,
                    false => pane.left.is_open && !has_focus_mode,
                };
                let can_be_seen = can_be_seen(window);
                let seen = Seen {
                    explorer: is_shown && can_be_seen,
                    tab: can_be_seen,
                    is_wide: !is_compact,
                };
                pane.follow(&around, seen, window, cx);
            });
        }
    }

    /// The agents with a tab in the open workspace.
    fn recipients(&self) -> Vec<Recipient> {
        let paned = self.shown_tabs().map(Tabs::paned);
        let panes = paned.into_iter().flat_map(|paned| paned.panes().open());
        let tabs = panes.flat_map(|pane| self.tabs_of(pane));
        let agent = |tab: Tab| match tab.subject {
            Subject::Agent(agent) => Some(Recipient {
                agent,
                label: tab.title.unwrap_or_else(|| "Agent".into()).into(),
                icon: Icon::of_provider(tab.provider.as_deref().unwrap_or_default()),
            }),
            _ => None,
        };
        tabs.filter_map(agent).collect()
    }

    /// The lines above a message box lead to the explorer, and from there to the tab.
    pub(crate) fn open_changed_lines(&mut self, cx: &mut Context<Self>) {
        let explorer = self.explorer().map(|pane| pane.read(cx).left.is_open);
        if self.is_compact || cfg!(target_os = "ios") || explorer == Some(true) {
            self.open_changes(cx);
        } else {
            self.open_beside_soon(|pane, _, cx| pane.go_to(ExplorerView::Changes, cx), cx);
        }
    }

    /// Shows the changes of the open workspace where there is room for them.
    pub(crate) fn open_changes(&mut self, cx: &mut Context<Self>) {
        let (window, screens) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                let size = window.viewport_size();
                let size = Viewport::new(size.width.into(), size.height.into());
                screens.update(cx, |screens, cx| {
                    if size.is_compact() || cfg!(target_os = "ios") {
                        screens.open_beside(
                            |pane, _, cx| pane.go_to(ExplorerView::Changes, cx),
                            window,
                            cx,
                        );
                        return;
                    }
                    let place = screens.opens_in(|beside| beside.changes);
                    if let Some(tabs) = screens.open_tabs() {
                        tabs.open_in(place, &Wish::Changes(None), None);
                    }
                    screens.show(window, cx);
                })
            });
        });
    }

    pub(crate) fn shown_tabs(&self) -> Option<&Tabs> {
        self.tabs.get(self.selected.as_ref()?)
    }

    /// Something in the explorer or among the changes leads to another tab.
    pub(crate) fn open_wanted(
        &mut self,
        key: &WorkspaceKey,
        from: From,
        wanted: &Wanted,
        cx: &mut Context<Self>,
    ) {
        if self.selected.as_ref() != Some(key) {
            return;
        }
        match (wanted, from) {
            (Wanted::File(file), from) => {
                let place = self.opens_in(|beside| match from {
                    From::Files => beside.explorer_files,
                    From::Explorer => beside.changes,
                    From::Tab(_) => beside.changed_files,
                });
                self.look_at(place, &Wish::File(file.clone()), cx);
            }
            (Wanted::FileBeside(file), _) => {
                self.open_at_side(&Wish::File(file.clone()), None, cx);
            }
            (Wanted::Changes(file), _) => {
                let place = self.opens_in(|beside| beside.changes);
                let wish = self.changes_at(file.clone(), cx);
                self.look_at(place, &wish, cx);
            }
            (Wanted::ChangesBeside(file), _) => {
                let wish = self.changes_at(Some(file.clone()), cx);
                self.open_at_side(&wish, None, cx);
            }
            (Wanted::Attach(parts), _) => self.attach_parts(key, parts, cx),
            (Wanted::Review(review), _) => self.attach_review(key, from, review.clone(), cx),
            (Wanted::LeaveReview, _) => self.leave_review(key, from, cx),
            (Wanted::Feedback(feedback), _) => self.send_feedback(feedback, cx),
            (Wanted::Reveal(path), _) => self.reveal_elsewhere(path.clone(), cx),
            (Wanted::EditFolder(path), _) => self.edit_folder(path.clone(), cx),
            (Wanted::Request, _) => {
                self.open_beside_soon(|pane, _, cx| pane.go_to(ExplorerView::PullRequest, cx), cx);
            }
            (Wanted::Download(file), _) => {
                if let Some(daemon) = self.hosts.daemon(&key.host) {
                    download(file.clone(), &**daemon, cx);
                }
            }
            // As in Paseo, on a phone the explorer still covers it.
            (Wanted::Commit(sha), _) => {
                if let Some(tabs) = self.open_tabs() {
                    tabs.go_to(Subject::Commit(sha.clone()));
                }
                self.show_soon(cx);
            }
        }
    }

    fn changes_at(&self, file: Option<String>, cx: &App) -> Wish {
        let at = (self.clock)(cx).timestamp().as_millisecond();
        Wish::Changes(file.map(|path| WantedFile { path, at }))
    }

    /// What Git can do in the open workspace. `None` without Git.
    pub(crate) fn git<'a>(&self, cx: &'a App) -> Option<&'a Entity<GitButton>> {
        self.explorer()?.read(cx).git(cx)
    }

    /// The shortcut for the changes does nothing without Git.
    pub(crate) fn open_view(
        &mut self,
        view: ExplorerView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if view == ExplorerView::Files || self.git(cx).is_some() {
            self.open_beside(|pane, _, cx| pane.go_to(view, cx), window, cx);
        }
    }

    /// Opens the explorer at a file or folder of the workspace.
    pub(crate) fn show_in_files(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entry = Target::Entry(path);
        self.open_beside(
            |pane, window, cx| pane.reveal(entry, window, cx),
            window,
            cx,
        );
    }

    /// The user wants to see a folder of the open workspace. Its path is from the workspace on, and "." is all of it.
    pub(crate) fn explore(&self, path: &str, cx: &mut Context<Self>) {
        let folder = Target::Folder {
            path: path.to_owned(),
            is_selected: false,
        };
        self.open_beside_soon(|pane, window, cx| pane.reveal(folder, window, cx), cx);
    }

    /// Opens the explorer and goes to something in it.
    fn open_beside(
        &mut self,
        go: impl FnOnce(&mut ExplorerPane, &mut Window, &mut Context<ExplorerPane>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Without the shell there is nothing left to show it in.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_explorer(window, cx));
        if let Some(pane) = self.explorer().cloned() {
            pane.update(cx, |pane, cx| go(pane, window, cx));
        }
        self.show(window, cx);
    }

    /// The same, once the window is done with what led here.
    fn open_beside_soon(
        &self,
        go: impl FnOnce(&mut ExplorerPane, &mut Window, &mut Context<ExplorerPane>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (window, screens) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| screens.open_beside(go, window, cx))
            });
        });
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

fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

/// A desktop shows a window also while the user works in another one. A phone shows only one app.
fn can_be_seen(window: &Window) -> bool {
    !cfg!(target_os = "ios") || window.is_window_active()
}
