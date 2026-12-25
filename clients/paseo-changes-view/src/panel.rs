//! Everything about the changes of one workspace.

use std::collections::HashSet;

use gpui::prelude::*;
use gpui::{
    AnyView, App, ClipboardItem, Context, Div, Entity, EventEmitter, Pixels, SharedString,
    Stateful, Subscription, Window, div, px, relative,
};
use paseo_changes::{Checkout, Commits, Comparison, Diff, Git};
use paseo_content::diff::Arrangement;
use paseo_git_actions::Hosting;
use paseo_protocol::ReviewAttachmentMode;
use paseo_review::{About, Key};
use paseo_ui::content::{Choices, Diffs, DiffsEvent};
use paseo_ui::file_menu::{FileAction, Offers, file_menu};
use paseo_ui::font::line_height;
use paseo_ui::layout::Viewport;
use paseo_ui::menu::{Entry, Item, Menu, MenuEvent, Opens};
use paseo_ui::names::Named;
use paseo_ui::pointer::sizing;
use paseo_ui::rail::{Rail, Resized};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::body::{Body, Says, Switched};
use crate::branches::{BranchEvent, Branches, Repository};
use crate::comments::{Comments, CommentsEvent, Subject};
use crate::commit_list::{CommitList, CommitsEvent};
use crate::files::{Files, FilesEvent, kind};
use crate::git_button::GitButton;
use crate::jump::{self, Jump, JumpEvent};
use crate::names;
use crate::reviews::{Attached, Feedback, Place, Recipient, Reviews};
use crate::toolbar::{Bar, Choice, Parts, comparison_menu, comparisons, option_menu};

/// What a panel is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shows {
    /// The changes, with the tree beside them.
    Both,
    /// Only the tree, in the sidebar. The changes are in a tab.
    Tree,
    /// Only the changes, in a tab.
    Changes,
}

/// What the daemon told of the folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    Checking,
    Known(Checkout),
}

/// All that a panel shows.
#[derive(Debug, Clone, Default)]
pub struct Told {
    pub status: Status,
    pub diff: Diff,
    /// Whether it is reading everything again. None if the daemon can't do that.
    pub refreshes: Option<bool>,
    pub hosting: Hosting,
    pub commits: Commits,
    /// The daemon can't be reached.
    pub is_offline: bool,
    /// The daemon can set the base of a worktree.
    pub sets_base: bool,
    /// The agents that have a tab in the workspace, in the order of the tabs.
    pub agents: Vec<Recipient>,
}

/// How a person likes to see changes, in every workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub arrangement: Arrangement,
    pub ignores_spaces: bool,
    pub wraps: bool,
    /// The sidebar has the changes too, and not only the tree.
    pub is_inline: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            arrangement: Arrangement::Unified,
            ignores_spaces: false,
            wraps: false,
            is_inline: false,
        }
    }
}

/// What was opened and moved in one panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub shows_tree: bool,
    pub tree_width: Pixels,
    pub shows_commits: bool,
    /// The paths of the files and folders that are closed.
    pub files: HashSet<String>,
    pub folders: HashSet<String>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            shows_tree: false,
            tree_width: px(220.),
            shows_commits: false,
            files: HashSet::new(),
            folders: HashSet::new(),
        }
    }
}

/// What the owner of a panel has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelEvent {
    /// Follow this comparison from now on.
    Compared(Comparison),
    /// Keep it, and set it in the other panels. Spaces also change what is followed.
    Preferred(Preferences),
    /// Keep it.
    Arranged(Layout),
    Refresh,
    /// Open the tab with the changes, at this file if there is one.
    OpenChanges(Option<String>),
    /// Open the commit with this name.
    OpenCommit(String),
    Branch(BranchEvent),
    /// Do it. The changes of a file that got another name are also those of the old name.
    File {
        action: FileAction,
        path: String,
        old_path: Option<String>,
    },
    /// Send this to the agent, and tell [`Reviews::was_sent`] how that went.
    Feedback(Feedback),
    /// What goes with the next message in this workspace. None if there is nothing any more.
    Attached(Option<Attached>),
}

/// What can be done with the text of the changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextAction {
    Copy,
    CopyLine,
    SelectAll,
}

/// It has the color of what it is in.
pub struct Panel {
    shows: Shows,
    told: Told,
    comparison: Comparison,
    preferences: Preferences,
    layout: Layout,
    offers: Offers,
    diffs: Entity<Diffs>,
    files: Entity<Files>,
    body: Entity<Body>,
    rail: Entity<Rail>,
    branches: Entity<Branches>,
    commits: Entity<CommitList>,
    jump: Entity<Jump>,
    comments: Option<(Place, Entity<Comments>, Subscription)>,
    bar: Parts<Self>,
    header_menu: Entity<Menu<FileAction>>,
    /// The file that the menu is about.
    header_path: String,
    text_menu: Entity<Menu<TextAction>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for Panel {}

impl Panel {
    /// `offers` is what a person can do with a file here. What was changed can only be taken back
    /// where nothing else is shown, so the panel leaves that out of the other comparisons.
    pub fn new(
        shows: Shows,
        look: Choices,
        offers: Offers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let layout = Layout::default();
        let now = offered(&offers, Comparison::default());
        let branches = cx.new(|cx| Branches::new(shows == Shows::Tree, cx));
        let commits = cx.new(|_| CommitList::new(look.mono.clone()));
        let jump = cx.new(|cx| Jump::new(now.clone(), window, cx));
        let diffs = cx.new(|cx| Diffs::new(vec![], look, cx));
        let files = cx.new(|cx| Files::new(now, cx));
        let body = cx.new(|_| Body::new(diffs.clone()));
        let rail = cx.new(|_| {
            let (body, files) = (AnyView::from(body.clone()), AnyView::from(files.clone()));
            Rail::new(names::RAIL, body, files, layout.tree_width)
        });
        let comparisons = cx.new(comparison_menu);
        let options = cx.new(option_menu);
        let header_menu = cx.new(|cx| file_menu(names::header(0), cx));
        let text_menu = cx.new(|cx| Menu::new(names::TEXT_MENU, Opens::Below, cx));
        let subscriptions = vec![
            cx.subscribe(&branches, |_, _, event, cx| {
                cx.emit(PanelEvent::Branch(event.clone()));
            }),
            cx.subscribe(&jump, |panel, _, event, cx| match event {
                JumpEvent::To(path) => panel.show_file(path, cx),
                JumpEvent::Wanted(action, path) => panel.want(*action, path.clone(), cx),
            }),
            cx.subscribe(&commits, |panel, commits, event, cx| match event {
                CommitsEvent::Chosen(sha) => cx.emit(PanelEvent::OpenCommit(sha.clone())),
                CommitsEvent::Toggled => {
                    panel.layout.shows_commits = commits.read(cx).is_open();
                    panel.keep_layout(cx);
                }
            }),
            cx.subscribe_in(&diffs, window, Self::hear_diffs),
            cx.subscribe(&files, Self::hear_files),
            cx.subscribe(&body, |panel, _, Switched(comparison), cx| {
                panel.compare(*comparison, cx);
            }),
            cx.subscribe(&rail, |panel, _, Resized(width), cx| {
                panel.layout.tree_width = *width;
                panel.keep_layout(cx);
            }),
            cx.subscribe(&comparisons, |panel, _, event, cx| match event {
                MenuEvent::Chosen(comparison) => panel.compare(*comparison, cx),
                MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
            }),
            cx.subscribe(&options, |panel, _, event, cx| match event {
                MenuEvent::Chosen(choice) => panel.choose(*choice, cx),
                MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
            }),
            cx.subscribe(&header_menu, |panel, _, event, cx| {
                if let MenuEvent::Chosen(action) = event {
                    let path = panel.header_path.clone();
                    panel.want(*action, path, cx);
                }
            }),
            cx.subscribe(&text_menu, |panel, _, event, cx| {
                if let MenuEvent::Chosen(action) = event {
                    panel.act_on_text(*action, cx);
                }
            }),
        ];
        Self {
            shows,
            told: Told::default(),
            comparison: Comparison::default(),
            preferences: Preferences::default(),
            layout,
            offers,
            diffs,
            files,
            body,
            rail,
            branches,
            commits,
            jump,
            comments: None,
            bar: Parts {
                comparisons,
                options,
                choose: Self::choose,
                toggle_tree: Self::toggle_tree,
                refresh: |_, cx| cx.emit(PanelEvent::Refresh),
            },
            header_menu,
            header_path: String::new(),
            text_menu,
            _subscriptions: subscriptions,
        }
    }

    /// Lets a person write about the changes, and send that to an agent. Without this, nobody can.
    pub fn review(&mut self, reviews: Entity<Reviews>, place: Place, cx: &mut Context<Self>) {
        let comments = cx.new(|cx| Comments::new(reviews, self.shows, cx));
        self.body
            .update(cx, |body, cx| body.float(comments.clone(), cx));
        let heard = cx.subscribe(&comments, |_, _, event, cx| {
            cx.emit(match event {
                CommentsEvent::Send(feedback) => PanelEvent::Feedback(feedback.clone()),
                CommentsEvent::Attached(attached) => PanelEvent::Attached(attached.clone()),
            });
        });
        let seen = cx.observe(&comments, |_, _, cx| cx.notify());
        self.comments = Some((place, comments, Subscription::join(heard, seen)));
        self.follow(cx);
        cx.notify();
    }

    /// Tells the comments which changes are shown.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some((place, comments, _)) = &self.comments else {
            return;
        };
        let mode = match self.comparison {
            Comparison::Uncommitted => ReviewAttachmentMode::Uncommitted,
            Comparison::Base => ReviewAttachmentMode::Base,
            Comparison::All => ReviewAttachmentMode::All,
        };
        let subject = self.git().map(|git| {
            let base = git.comparison_base.as_deref().or(git.base.as_deref());
            Subject {
                key: Key::new(
                    &place.host,
                    place.workspace.as_deref(),
                    &place.folder,
                    mode,
                    base,
                    self.preferences.ignores_spaces,
                ),
                about: About {
                    folder: place.folder.clone(),
                    mode,
                    base: base.map(str::to_owned),
                },
            }
        });
        let files = match &self.told.diff {
            Diff::Files { files, .. } => files.clone(),
            Diff::Loading(_) | Diff::Failed(_) => vec![],
        };
        let agents = (self.told.agents.clone(), self.told.is_offline);
        comments.update(cx, |comments, cx| {
            comments.follow(subject, files, agents, cx)
        });
    }

    /// Shows what the daemon told. It can be called at every change.
    pub fn tell(&mut self, told: Told, cx: &mut Context<Self>) {
        let (files, all) = match &told.diff {
            Diff::Loading(files) => (vec![], files.clone()),
            Diff::Files { files, .. } => (files.clone(), files.clone()),
            Diff::Failed(_) => (vec![], vec![]),
        };
        self.diffs
            .update(cx, |diffs, cx| diffs.set_files(files, cx));
        self.jump
            .update(cx, |jump, cx| jump.set_files(all.clone(), cx));
        self.files.update(cx, |tree, cx| tree.set_files(all, cx));
        self.commits.update(cx, |list, cx| {
            list.set_commits(told.commits.clone(), cx);
        });
        self.told = told;
        let repository = self.git().map(|git| Repository {
            git: git.clone(),
            hosting: self.told.hosting.clone(),
            is_offline: self.told.is_offline,
            sets_base: self.told.sets_base,
        });
        self.branches
            .update(cx, |branches, cx| branches.show(repository, cx));
        self.follow(cx);
        self.say(cx);
    }

    /// The answer to [`BranchEvent::List`].
    pub fn tell_branches(&mut self, told: Result<Vec<String>, String>, cx: &mut Context<Self>) {
        self.branches
            .update(cx, |branches, cx| branches.tell_branches(told, cx));
    }

    /// The answer to [`BranchEvent::FindBases`] with this text. It has whole references.
    pub fn tell_bases(
        &mut self,
        text: &str,
        told: Result<Vec<String>, String>,
        cx: &mut Context<Self>,
    ) {
        self.branches
            .update(cx, |branches, cx| branches.tell_bases(text, told, cx));
    }

    /// The answer to [`BranchEvent::SetBase`].
    pub fn base_was_set(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.branches.update(cx, |branches, cx| {
            branches.base_was_set(result, window, cx);
        });
    }

    /// The Git button for narrow windows, where the header has none.
    pub fn git_button<'a>(&self, cx: &'a App) -> &'a Entity<GitButton> {
        self.branches.read(cx).git_button()
    }

    /// What the panel compares, which is the same for all panels of a workspace.
    pub fn set_comparison(&mut self, comparison: Comparison, cx: &mut Context<Self>) {
        if self.comparison != comparison {
            self.comparison = comparison;
            self.offer(cx);
            self.follow(cx);
            self.say(cx);
        }
    }

    /// What a person can do may change with the daemon.
    pub fn set_offers(&mut self, offers: Offers, cx: &mut Context<Self>) {
        self.offers = offers;
        self.offer(cx);
    }

    fn offer(&mut self, cx: &mut Context<Self>) {
        let now = offered(&self.offers, self.comparison);
        self.jump.update(cx, |jump, cx| jump.set_offers(&now, cx));
        self.files.update(cx, |files, _| files.set_offers(now));
    }

    pub fn set_preferences(&mut self, preferences: Preferences, cx: &mut Context<Self>) {
        if self.preferences != preferences {
            self.preferences = preferences;
            self.diffs.update(cx, |diffs, cx| {
                diffs.set_wraps(preferences.wraps, cx);
            });
            self.follow(cx);
            self.say(cx);
        }
    }

    pub fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if self.layout == layout {
            return;
        }
        self.diffs.update(cx, |diffs, cx| {
            diffs.set_collapsed(layout.files.clone(), cx);
        });
        self.files.update(cx, |tree, cx| {
            tree.set_closed(layout.folders.clone(), cx);
        });
        self.rail
            .update(cx, |rail, cx| rail.set_width(layout.tree_width, cx));
        self.commits.update(cx, |list, cx| {
            list.set_open(layout.shows_commits, cx);
        });
        self.layout = layout;
        cx.notify();
    }

    pub fn set_look(&mut self, look: Choices, cx: &mut Context<Self>) {
        let mono = look.mono.clone();
        self.commits.update(cx, |list, cx| list.set_mono(mono, cx));
        self.diffs.update(cx, |diffs, cx| diffs.set_look(look, cx));
    }

    /// Goes to a file as soon as it is there.
    pub fn show_file(&mut self, path: &str, cx: &mut Context<Self>) {
        self.diffs.update(cx, |diffs, cx| diffs.show_file(path, cx));
        self.keep_closed_files(cx);
    }

    fn git(&self) -> Option<&Git> {
        match &self.told.status {
            Status::Checking => None,
            Status::Known(checkout) => checkout.git.as_ref(),
        }
    }

    fn say(&mut self, cx: &mut Context<Self>) {
        let says = self.says();
        self.body.update(cx, |body, cx| body.say(says, cx));
        cx.notify();
    }

    fn says(&self) -> Says {
        let checkout = match &self.told.status {
            Status::Checking => return Says::Checking,
            Status::Known(checkout) => checkout,
        };
        if let Some(error) = &checkout.error {
            return Says::Failed(error.clone().into());
        }
        let Some(git) = &checkout.git else {
            return Says::NotGit;
        };
        match &self.told.diff {
            Diff::Loading(_) => Says::Loading,
            Diff::Failed(problem) => Says::Failed(problem.message.clone().into()),
            Diff::Files { files, .. } if !files.is_empty() => Says::Nothing,
            Diff::Files {
                is_too_large: true, ..
            } => Says::TooLarge,
            Diff::Files { .. } => Says::Empty(match self.comparison {
                // It may only look as if nothing changed.
                _ if self.preferences.ignores_spaces => None,
                Comparison::Base if git.is_dirty => Some(Comparison::Uncommitted),
                Comparison::Uncommitted if git.ahead > 0 => Some(Comparison::Base),
                _ => None,
            }),
        }
    }

    fn compare(&mut self, comparison: Comparison, cx: &mut Context<Self>) {
        self.set_comparison(comparison, cx);
        cx.emit(PanelEvent::Compared(comparison));
    }

    fn toggle_tree(&mut self, cx: &mut Context<Self>) {
        self.layout.shows_tree = !self.layout.shows_tree;
        self.keep_layout(cx);
    }

    fn keep_layout(&mut self, cx: &mut Context<Self>) {
        cx.emit(PanelEvent::Arranged(self.layout.clone()));
        cx.notify();
    }

    /// Files are also opened and closed by a press on their header.
    fn keep_closed_files(&mut self, cx: &mut Context<Self>) {
        let closed = self.diffs.read(cx).collapsed();
        if self.layout.files != *closed {
            self.layout.files = closed.clone();
            self.keep_layout(cx);
        }
    }

    fn choose(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let mut preferences = self.preferences;
        match choice {
            Choice::OpenTab => return cx.emit(PanelEvent::OpenChanges(None)),
            Choice::CollapseAll | Choice::ExpandAll => {
                let closed = match (&self.told.diff, choice) {
                    (Diff::Files { files, .. }, Choice::CollapseAll) => {
                        files.iter().map(|file| file.path.clone()).collect()
                    }
                    _ => HashSet::new(),
                };
                self.diffs
                    .update(cx, |diffs, cx| diffs.set_collapsed(closed, cx));
                return self.keep_closed_files(cx);
            }
            Choice::Arrangement => {
                preferences.arrangement = match preferences.arrangement {
                    Arrangement::Unified => Arrangement::Split,
                    Arrangement::Split => Arrangement::Unified,
                }
            }
            Choice::Spaces => preferences.ignores_spaces = !preferences.ignores_spaces,
            Choice::Wrap => preferences.wraps = !preferences.wraps,
            Choice::Inline => preferences.is_inline = !preferences.is_inline,
        }
        self.set_preferences(preferences, cx);
        cx.emit(PanelEvent::Preferred(preferences));
    }

    fn hear_files(&mut self, files: Entity<Files>, event: &FilesEvent, cx: &mut Context<Self>) {
        match event {
            FilesEvent::Chosen(path) if self.shows == Shows::Tree => {
                cx.emit(PanelEvent::OpenChanges(Some(path.clone())));
            }
            FilesEvent::Chosen(path) => self.show_file(path, cx),
            FilesEvent::Folded => {
                self.layout.folders = files.read(cx).closed().clone();
                self.keep_layout(cx);
            }
            FilesEvent::Wanted(action, path) => self.want(*action, path.clone(), cx),
        }
    }

    fn want(&mut self, action: FileAction, path: String, cx: &mut Context<Self>) {
        let files = match &self.told.diff {
            Diff::Loading(files) | Diff::Files { files, .. } => files.as_slice(),
            Diff::Failed(_) => &[],
        };
        let file = files.iter().find(|file| file.path == path);
        let old_path = file.and_then(|file| file.old_path.clone());
        cx.emit(PanelEvent::File {
            action,
            path,
            old_path,
        });
    }

    fn act_on_text(&mut self, action: TextAction, cx: &mut Context<Self>) {
        let diffs = self.diffs.read(cx);
        let copied = match action {
            TextAction::Copy => diffs.copied(),
            TextAction::CopyLine => diffs.menu_line(),
            TextAction::SelectAll => {
                return self.diffs.update(cx, |diffs, cx| diffs.select_all(cx));
            }
        };
        if let Some(copied) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
        }
    }

    fn hear_diffs(
        &mut self,
        diffs: &Entity<Diffs>,
        event: &DiffsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            DiffsEvent::Pressed { .. } => self.keep_closed_files(cx),
            DiffsEvent::Commented(spot) => {
                if let Some((_, comments, _)) = &self.comments {
                    comments.update(cx, |comments, cx| comments.start(spot.clone(), cx));
                }
            }
            DiffsEvent::HeaderMenu { path, at } => {
                let Diff::Files { files, .. } = &self.told.diff else {
                    return;
                };
                let Some(index) = files.iter().position(|file| file.path == *path) else {
                    return;
                };
                let row = (&names::header(index), kind(&files[index]));
                self.header_path.clone_from(path);
                let offers = offered(&self.offers, self.comparison);
                offers.open(&self.header_menu, row, *at, window, cx);
            }
            DiffsEvent::TextMenu { at } => {
                let shown = diffs.read(cx);
                let (has_text, has_line) = (shown.copied().is_some(), shown.menu_line().is_some());
                let copy = Item::new(names::COPY, "Copy", TextAction::Copy);
                let line = Item::new(names::COPY_LINE, "Copy line", TextAction::CopyLine);
                let all = Item::new(names::SELECT_ALL, "Select all", TextAction::SelectAll);
                let entries = vec![
                    copy.disabled(!has_text).into(),
                    line.disabled(!has_line).into(),
                    Entry::Separator,
                    all.into(),
                ];
                self.text_menu.update(cx, |menu, cx| {
                    menu.show(entries, cx);
                    menu.open_at(*at, window, cx);
                });
            }
        }
    }

    /// Where the commits of the branch go, if it is another branch.
    fn committed(git: &Git) -> Option<SharedString> {
        let branch = git.branch.as_deref().unwrap_or("Unknown");
        let base = git.base_name().unwrap_or("base");
        (branch != base).then(|| format!("{branch} -> {base}").into())
    }

    /// What is missing to work with the host of the repository, and what it did not tell.
    fn notices(&self, window: &Window, cx: &App) -> Vec<Stateful<Div>> {
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        let text = |name, text: String| {
            div()
                .named(name)
                .flex_none()
                .px_3()
                .text_size(size)
                .line_height(line_height(size, window))
                .child(text)
        };
        let hosting = &self.told.hosting;
        let remote = self.git().and_then(|git| git.remote.as_deref());
        let setup = hosting.forge.setup(hosting.sign_in, remote).map(|setup| {
            text(names::SETUP, setup)
                .mx_3()
                .mb_2()
                .py_2()
                .border_1()
                .border_color(theme.colors.border)
                .rounded(radius::MD)
                .bg(theme.colors.surface1)
                .text_color(theme.colors.foreground_muted)
        });
        let problem = hosting.problem.clone().filter(|_| hosting.is_connected);
        let problem = problem.map(|problem| {
            text(names::REQUEST_PROBLEM, problem)
                .pb_1()
                .text_color(theme.colors.destructive)
        });
        setup.into_iter().chain(problem).collect()
    }

    fn toolbar(&self, is_compact: bool, cx: &mut Context<Self>) -> Option<Bar> {
        let git = self.git()?;
        let files = match &self.told.diff {
            Diff::Files { files, .. } => files.as_slice(),
            Diff::Loading(_) | Diff::Failed(_) => &[],
        };
        let counts = files.iter().fold((0, 0), |(added, deleted), file| {
            (added + file.additions, deleted + file.deletions)
        });
        let is_closed = |path: &String| self.layout.files.contains(path);
        let bar = Bar {
            comparison: self.comparison,
            counts: (!matches!(self.told.diff, Diff::Loading(_))).then_some(counts),
            shows: self.shows,
            preferences: self.preferences,
            is_compact,
            has_files: !files.is_empty(),
            all_are_closed: files.iter().all(|file| is_closed(&file.path)),
            shows_tree: self.layout.shows_tree,
            refreshes: self.told.refreshes,
        };
        let modes = comparisons(self.comparison, Self::committed(git));
        let options = bar.options();
        self.bar
            .comparisons
            .update(cx, |menu, cx| menu.show(modes, cx));
        self.bar
            .options
            .update(cx, |menu, cx| menu.show(options, cx));
        Some(bar)
    }
}

/// What can be done with the files of a comparison.
fn offered(offers: &Offers, comparison: Comparison) -> Offers {
    let mut offers = offers.clone();
    if comparison != Comparison::Uncommitted {
        offers
            .actions
            .retain(|action| *action != FileAction::Discard);
    }
    offers
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = window.viewport_size();
        let is_compact = Viewport::new(area.width.into(), area.height.into()).is_compact();
        // A narrow window has no room for two sides.
        let arrangement = if is_compact {
            Arrangement::Unified
        } else {
            self.preferences.arrangement
        };
        self.diffs
            .update(cx, |diffs, cx| diffs.set_arrangement(arrangement, cx));
        let has_files = match &self.told.diff {
            Diff::Loading(files) | Diff::Files { files, .. } => !files.is_empty(),
            Diff::Failed(_) => false,
        };
        let is_loaded = matches!(self.told.diff, Diff::Files { .. });
        let jumps = is_compact && self.shows == Shows::Both && has_files && is_loaded;
        let jump = if jumps { jump::ROOM } else { px(0.) };
        let mut room = jump;
        let mut notes = None;
        if let Some((_, comments, _)) = &self.comments {
            comments.update(cx, |comments, cx| {
                comments.prepare(is_compact, window, cx);
                comments.set_below(jump, cx);
                room += comments.covered(is_compact, window, cx);
                notes = comments.notes(is_compact, cx);
            });
        }
        if room > px(0.) {
            room += window.insets().safe_area.bottom;
        }
        self.diffs.update(cx, |diffs, cx| {
            diffs.set_inset(room, cx);
            diffs.set_notes(notes, cx);
        });
        let content = match self.shows {
            Shows::Tree if has_files => AnyView::from(self.files.clone()),
            Shows::Both if has_files && self.layout.shows_tree && !is_compact => {
                self.rail.clone().into()
            }
            Shows::Both | Shows::Tree | Shows::Changes => self.body.clone().into(),
        };
        let bar = self.toolbar(is_compact, cx);
        let bar = bar.map(|bar| bar.draw(&self.bar, sizing(window, cx), window, cx));
        let is_git = self.git().is_some() && self.shows != Shows::Changes;
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(is_git.then(|| self.branches.clone()))
            .children(bar)
            .children(self.notices(window, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(content)
                    .children(jumps.then(|| self.jump.clone())),
            )
            .children((self.shows != Shows::Changes).then(|| {
                // The files keep half of the room.
                div()
                    .flex_shrink_1()
                    .min_h_0()
                    .max_h(relative(0.5))
                    .flex()
                    .flex_col()
                    .child(self.commits.clone())
            }))
            .child(self.header_menu.clone())
            .child(self.text_menu.clone())
    }
}
