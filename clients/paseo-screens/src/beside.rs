//! The explorer of the open workspace, and its buttons in the header.

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, Window};
use paseo_changes_view::{GitButton, Recipient};
use paseo_editors_view::OpenButton;
use paseo_files::Target;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Viewport;
use paseo_ui::shell::{Explorer, ExplorerMoved, Shell};
use paseo_workspaces::{
    Dock, ExplorerView, PanedTabs, Subject, Tab, Tabs, ToldOfTree, WantedFile, Wish, WorkspaceKey,
};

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

    pub(crate) fn beside(&self) -> Option<Explorer> {
        self.explorer()?;
        let own = self.shown_tabs()?.explorer();
        let (tabs, body) = self.paned.explorer();
        Some(Explorer {
            tabs,
            body,
            is_open: own.is_open,
            width: own.width,
        })
    }

    pub(crate) fn actions(&self, cx: &mut App) -> Option<AnyView> {
        let pane = self.explorer()?.clone();
        let open = self.elsewhere.button.clone();
        Some(cx.new(|_| Buttons(open, pane)).into())
    }

    /// Whether the explorer of the open workspace is to see.
    pub(crate) fn sees_explorer(&self) -> bool {
        let is_open = self
            .shown_tabs()
            .is_some_and(|tabs| tabs.explorer().is_open);
        match self.is_compact {
            true => self.explorer_covers,
            false => is_open && !self.wants_focus_mode,
        }
    }

    /// It opens when the user goes to one of its tabs, and may close when it loses the last one.
    pub(crate) fn follow_way_to_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_tabs().is_some_and(Tabs::take_way_to_explorer) {
            self.open_explorer(window, cx);
        }
        // The shell may be the one that makes the screens now.
        let screens = cx.weak_entity();
        cx.defer(move |cx| {
            // Without them there is nothing to follow.
            let Some(screens) = screens.upgrade() else {
                return;
            };
            let screens = screens.read(cx);
            let own = screens.shown_tabs().filter(|_| !screens.is_compact);
            if let Some(is_open) = own.map(|tabs| tabs.explorer().is_open) {
                // Without the shell there is nothing left to show it in.
                let shell = screens.shell.clone();
                let _ = shell.update(cx, |shell, cx| shell.follow_explorer(is_open, cx));
            }
        });
    }

    fn open_explorer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Without the shell there is nothing left to show it in.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_explorer(window, cx));
        if let Some(tabs) = self.open_tabs().filter(|_| !is_compact(window)) {
            tabs.open_explorer(true);
        }
    }

    /// Only the open workspace has something to follow.
    pub(crate) fn follow_explorers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_compact = is_compact(window);
        let near = self.near(cx);
        let seen = self.seen_tabs();
        let sees_explorer = self.sees_explorer();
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
            agents: self.recipients(cx),
            near,
        };
        for (key, pane) in &self.explorers {
            let is_open = self.selected.as_ref() == Some(key) && self.away.is_none();
            if !is_open || !self.is_here() {
                pane.update(cx, |pane, cx| pane.rest(cx));
                continue;
            }
            pane.update(cx, |pane, cx| {
                let can_be_seen = can_be_seen(window);
                let seen = Seen {
                    explorer: sees_explorer && can_be_seen,
                    tab: can_be_seen,
                    is_wide: !is_compact,
                };
                pane.follow(&around, seen, window, cx);
            });
        }
        self.find_request(cx);
    }

    /// The pull request gets a tab by itself, once for each workspace.
    fn find_request(&mut self, cx: &mut Context<Self>) {
        let explorer = self.explorer().filter(|_| self.is_here());
        if explorer.is_none_or(|pane| !pane.read(cx).gives_request()) {
            return;
        }
        let place = self.request_opens_in();
        if self
            .open_tabs()
            .is_some_and(|tabs| tabs.found_request(place))
        {
            self.show_soon(cx);
        }
    }

    /// What the tabs of the open workspace show that nobody tells about them.
    pub(crate) fn told_of_tree(&self, cx: &App) -> ToldOfTree {
        let explorer = self.explorer().map(|pane| pane.read(cx));
        ToldOfTree {
            setup: self.setup_status(),
            request: explorer.and_then(ExplorerPane::request_title).cloned(),
        }
    }

    /// The agents with a tab in the open workspace.
    fn recipients(&self, cx: &App) -> Vec<Recipient> {
        let paned = self.shown_tabs().map(Tabs::paned);
        let panes = paned.into_iter().map(PanedTabs::panes);
        let panes = panes.flat_map(|panes| panes.open().into_iter().chain(panes.docked()));
        let tabs = panes.flat_map(|pane| self.tabs_of(pane, cx));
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
        let is_open = self
            .shown_tabs()
            .is_some_and(|tabs| tabs.explorer().is_open);
        if !self.has_panes() || is_open {
            self.open_changes(cx);
        } else {
            self.open_beside_soon(ExplorerView::Changes, |_, _, _| {}, cx);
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
                        return screens.open_beside(ExplorerView::Changes, window, cx);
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
            (Wanted::AddToChat(path), _) => self.add_to_chat(key, path, cx),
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
                self.go_to_request(cx);
                self.show_soon(cx);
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

    /// Goes to the pull request, where the user wants to have it.
    fn go_to_request(&mut self, cx: &mut Context<Self>) {
        let place = self.request_opens_in();
        let Some(tabs) = self.open_tabs() else {
            return;
        };
        tabs.go_to_request(place);
        let paned = tabs.paned();
        let pane = paned.pane_of(&Subject::PULL_REQUEST);
        if pane.is_some_and(|pane| paned.dock_of(pane) == Dock::Main) {
            // Without the shell there is nothing left that is covered.
            let _ = self.shell.update(cx, |shell, cx| shell.uncover(cx));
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
        match view {
            ExplorerView::Files => self.open_beside(view, window, cx),
            _ if self.git(cx).is_none() => {}
            ExplorerView::Changes => self.open_beside(view, window, cx),
            ExplorerView::PullRequest => {
                self.go_to_request(cx);
                self.show(window, cx);
            }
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
        self.open_beside(ExplorerView::Files, window, cx);
        self.reveal(entry, window, cx);
    }

    /// The user wants to see a folder of the open workspace. Its path is from the workspace on, and "." is all of it.
    pub(crate) fn explore(&self, path: &str, cx: &mut Context<Self>) {
        let folder = Target::Folder {
            path: path.to_owned(),
            is_selected: false,
        };
        let reveal = |screens: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            screens.reveal(folder, window, cx);
        };
        self.open_beside_soon(ExplorerView::Files, reveal, cx);
    }

    fn reveal(&self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.explorer().cloned() {
            pane.update(cx, |pane, cx| pane.reveal(target, window, cx));
        }
    }

    /// Opens the explorer and goes to this tab in it.
    fn open_beside(&mut self, view: ExplorerView, window: &mut Window, cx: &mut Context<Self>) {
        self.open_explorer(window, cx);
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to_in_explorer(&Subject::View(view));
        }
        self.show(window, cx);
    }

    /// The same, once the window is done with what led here.
    fn open_beside_soon(
        &self,
        view: ExplorerView,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let (window, screens) = (self.window, cx.weak_entity());
        cx.defer(move |cx| {
            // There may be no window any more.
            let _ = window.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    screens.open_beside(view, window, cx);
                    then(screens, window, cx);
                })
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
        match (*moved, self.open_tabs()) {
            (ExplorerMoved::Open(is_open), Some(tabs)) => tabs.open_explorer(is_open),
            (ExplorerMoved::Width(width), Some(tabs)) => tabs.widen_explorer(width),
            (ExplorerMoved::Over(covers), _) => self.explorer_covers = covers,
            (_, None) => {}
        }
        self.show(window, cx);
    }
}

pub(crate) fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

/// A desktop shows a window also while the user works in another one. A phone shows only one app.
fn can_be_seen(window: &Window) -> bool {
    !cfg!(target_os = "ios") || window.is_window_active()
}
