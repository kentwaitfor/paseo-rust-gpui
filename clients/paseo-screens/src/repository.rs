//! The repository of the open workspace: what the daemon tells of it, and what the user does with it.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, SharedString, Subscription, Task};
use paseo_changes::{Checkout as Seen, Commits, Comparison, Diff, File, Place};
use paseo_changes_view::{GitButton, GitButtonStyle, GitEvent, Status, Told};
use paseo_client::checkouts::{
    self, ActionKind, CheckoutStatus, Fetched, MergeMethod, PullRequestStatus,
};
use paseo_git_actions::{
    Action, Actions, Archiving, Forge, Hosting, Method, Progress, Repository as State, Ship,
    SignIn, Situation,
};
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};

use crate::daemon::{Can, Checkout, Daemon, FromCheckout, Look};

/// How long it says why something can't be done.
const REFUSAL_STAYS: std::time::Duration = std::time::Duration::from_millis(3200);

/// The user wants to archive the workspace.
pub(crate) struct ToArchive;

impl EventEmitter<ToArchive> for Repository {}

/// Who sees what of a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Watcher {
    Explorer,
    Tab,
    /// Only needs to know which commits there are.
    Commit,
}

pub(crate) struct Repository {
    workspace: String,
    can: Can,
    is_connected: bool,
    archiving: Archiving,
    checkout: Rc<dyn Checkout>,
    status: Fetched<CheckoutStatus>,
    request: Fetched<PullRequestStatus>,
    commits: Fetched<checkouts::Commits>,
    diff: Diff,
    /// All that show changes compare the same.
    comparison: Comparison,
    ignores_spaces: bool,
    watchers: BTreeSet<Watcher>,
    progress: BTreeMap<ActionKind, checkouts::Progress>,
    /// How this repository is usually shipped, and where it is.
    ship: (Option<String>, Ship),
    has_shipped: bool,
    /// For the header.
    button: Entity<GitButton>,
    _pressed: Subscription,
}

impl Repository {
    /// Follows the folder of a workspace for as long as it is there.
    pub(crate) fn new(
        workspace: &str,
        folder: &str,
        comparison: Comparison,
        daemon: &dyn Daemon,
        cx: &mut Context<Self>,
    ) -> Self {
        let button = cx.new(|cx| GitButton::new(GitButtonStyle::Split, cx));
        let own = cx.weak_entity();
        let hear = move |news, cx: &mut App| {
            // Another workspace may be open by now.
            let _ = own.update(cx, |own, cx| own.hear(news, cx));
        };
        Self {
            workspace: workspace.to_owned(),
            can: Can::default(),
            is_connected: false,
            archiving: Archiving::Impossible,
            checkout: daemon.checkout(folder, Box::new(hear), cx),
            status: Fetched::default(),
            request: Fetched::default(),
            commits: Fetched::default(),
            diff: Diff::default(),
            comparison,
            ignores_spaces: false,
            watchers: BTreeSet::new(),
            progress: BTreeMap::new(),
            ship: (None, Ship::default()),
            has_shipped: false,
            _pressed: cx.subscribe(&button, |own, _, event, cx| own.act(event, cx)),
            button,
        }
    }

    pub(crate) fn button(&self) -> &Entity<GitButton> {
        &self.button
    }

    /// False also as long as nobody knows.
    pub(crate) fn is_git(&self) -> bool {
        let status = self.status.value.as_ref();
        status.is_some_and(|status| status.git.is_some())
    }

    pub(crate) fn follow(
        &mut self,
        can: Can,
        is_connected: bool,
        archiving: Archiving,
        cx: &mut Context<Self>,
    ) {
        if (self.can, self.is_connected, self.archiving) != (can, is_connected, archiving) {
            (self.can, self.is_connected, self.archiving) = (can, is_connected, archiving);
            self.show(cx);
        }
    }

    pub(crate) fn can(&self) -> Can {
        self.can
    }

    pub(crate) fn comparison(&self) -> Comparison {
        self.comparison
    }

    pub(crate) fn compare(&mut self, comparison: Comparison, cx: &mut Context<Self>) {
        self.comparison = comparison;
        self.look(cx);
        cx.notify();
    }

    /// The commits are only listed, and changes only followed, while somebody sees them.
    pub(crate) fn watch(&mut self, watcher: Watcher, sees: bool, cx: &mut App) {
        match sees {
            true => self.watchers.insert(watcher),
            false => self.watchers.remove(&watcher),
        };
        self.look(cx);
    }

    pub(crate) fn ignore_spaces(&mut self, ignores: bool, cx: &mut App) {
        self.ignores_spaces = ignores;
        self.look(cx);
    }

    fn look(&self, cx: &mut App) {
        let shows_changes = |watcher: &Watcher| *watcher != Watcher::Commit;
        let look = Look {
            comparison: self.comparison,
            ignores_spaces: self.ignores_spaces,
        };
        let look = self.watchers.iter().any(shows_changes).then_some(look);
        self.checkout.look(look, cx);
        self.checkout.list_commits(!self.watchers.is_empty(), cx);
    }

    pub(crate) fn is_connected(&self) -> bool {
        self.is_connected
    }

    pub(crate) fn commits(&self) -> &Fetched<checkouts::Commits> {
        &self.commits
    }

    pub(crate) fn file_in_commit(
        &self,
        sha: &str,
        path: &str,
        cx: &mut App,
    ) -> Task<Result<Option<File>, String>> {
        self.checkout.file_in_commit(sha, path, cx)
    }

    /// Where the files are that changed.
    pub(crate) fn place(&self) -> Option<Place> {
        self.status.value.as_deref().map(Place::of)
    }

    fn hear(&mut self, news: FromCheckout, cx: &mut Context<Self>) {
        match news {
            FromCheckout::Status(status) => self.status = status,
            FromCheckout::PullRequest(request) => self.request = request,
            FromCheckout::Commits(commits) => self.commits = commits,
            FromCheckout::Changes(diff) => self.diff = diff,
            FromCheckout::Progress(progress) => self.progress = progress,
        }
        self.show(cx);
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let root = self.root();
        if self.ship.0 != root {
            let ship = root.as_deref().map(|root| read_ship(root, cx));
            self.ship = (root, ship.unwrap_or_default());
        }
        let actions = self.actions();
        self.button
            .update(cx, |button, cx| button.show(actions, cx));
        cx.notify();
    }

    fn root(&self) -> Option<String> {
        let git = self.status.value.as_ref()?.git.as_ref()?;
        Some(git.root.clone()).filter(|root| !root.is_empty())
    }

    fn hosting(&self) -> Hosting {
        let mut hosting = self
            .request
            .value
            .as_deref()
            .map(Hosting::from)
            .unwrap_or_default();
        // A daemon that only knows GitHub can't say anything about the others.
        if !self.can.use_other_forges && hosting.forge != Forge::GitHub {
            hosting.sign_in = SignIn::NothingToDo;
        }
        hosting
    }

    /// Nothing outside of a repository.
    fn actions(&self) -> Actions {
        let Some(repository) = self.status.value.as_deref().and_then(State::of) else {
            return Actions::default();
        };
        let situation = Situation {
            repository: &repository,
            hosting: &self.hosting(),
            sets_auto_merge: self.can.set_auto_merge,
            ship: self.ship.1,
            has_shipped: self.has_shipped,
            archiving: self.archiving,
        };
        situation.actions(|action| {
            let progress = kind(action).map(|kind| self.progress_of(kind));
            match progress.unwrap_or_default() {
                checkouts::Progress::Idle => Progress::Idle,
                checkouts::Progress::Running => Progress::Running,
                checkouts::Progress::Done => Progress::Done,
            }
        })
    }

    fn progress_of(&self, kind: ActionKind) -> checkouts::Progress {
        self.progress.get(&kind).copied().unwrap_or_default()
    }

    /// Everything for the panel of changes.
    pub(crate) fn told(&self) -> Told {
        let status = match (&self.status.value, &self.status.failure) {
            (Some(status), _) => Status::Known(Seen::from(&**status)),
            (None, Some(failure)) => Status::Known(Seen {
                git: None,
                error: Some(failure.to_string()),
            }),
            (None, None) => Status::Checking,
        };
        let is_refreshing = self.progress_of(ActionKind::Refresh) == checkouts::Progress::Running;
        Told {
            status,
            diff: self.diff.clone(),
            refreshes: self.can.refresh.then_some(is_refreshing),
            hosting: self.hosting(),
            commits: match self.can.list_commits {
                true => Commits::from(&self.commits),
                false => Commits::Unsupported,
            },
            is_offline: !self.is_connected,
            sets_base: self.can.set_base,
        }
    }

    pub(crate) fn act(&mut self, event: &GitEvent, cx: &mut Context<Self>) {
        match event {
            GitEvent::Refused(why) => {
                toast::show(Toast::info(why.clone()).stays(REFUSAL_STAYS), cx);
            }
            GitEvent::Run(action) => self.run(*action, cx),
        }
    }

    fn run(&mut self, action: Action, cx: &mut Context<Self>) {
        if action == Action::Request
            && let Some(request) = self.hosting().request
        {
            return cx.open_url(&request.url);
        }
        let git = self.status.value.as_ref().and_then(|own| own.git.as_ref());
        let base = git.and_then(|git| git.base.clone());
        let base = base.filter(|base| !base.is_empty());
        let asked = match (action, base) {
            (Action::MergeBranch | Action::MergeFromBase, None) => {
                toast::show(Toast::error("Base ref unavailable"), cx);
                return;
            }
            (Action::MergeBranch, Some(base)) => checkouts::Action::MergeInto(base),
            (Action::MergeFromBase, Some(base)) => checkouts::Action::MergeFrom(base),
            (Action::Commit, _) => checkouts::Action::Commit,
            (Action::Pull, _) => checkouts::Action::Pull,
            (Action::Push, _) => checkouts::Action::Push,
            (Action::PullAndPush, _) => checkouts::Action::PullAndPush,
            (Action::Request, _) => checkouts::Action::CreatePullRequest,
            (Action::MergeRequest(how), _) => checkouts::Action::MergePullRequest(method(how)),
            (Action::EnableAutoMerge(how), _) => checkouts::Action::EnableAutoMerge(method(how)),
            (Action::DisableAutoMerge, _) => checkouts::Action::DisableAutoMerge,
            (Action::Archive, _) => {
                cx.emit(ToArchive);
                return;
            }
        };
        if let Some(ship) = action.prefers() {
            self.prefer(ship, cx);
        }
        let offers = self.actions();
        let offer = offers.all().find(|offer| offer.action == action);
        let done: SharedString = offer
            .map(|offer| offer.done.clone().into())
            .unwrap_or_default();
        let running = self.checkout.run(asked, cx);
        cx.spawn(async move |own, cx| {
            let result = running.await;
            cx.update(|cx| match result {
                Ok(()) => {
                    if action.ships() {
                        let _ = own.update(cx, |own, cx| {
                            own.has_shipped = true;
                            own.show(cx);
                        });
                    }
                    toast::show(Toast::success(done), cx);
                }
                Err(why) => complain(why, action.failed(), cx),
            });
        })
        .detach();
    }

    fn prefer(&mut self, ship: Ship, cx: &mut Context<Self>) {
        self.ship.1 = ship;
        if let Some(root) = &self.ship.0 {
            let text = match ship {
                Ship::Request => "pr",
                Ship::Merge => "merge",
            };
            storage(cx).write(&ship_name(root), text);
        }
        self.show(cx);
    }

    pub(crate) fn refresh(&self, cx: &mut Context<Self>) {
        if self.progress_of(ActionKind::Refresh) == checkouts::Progress::Running {
            return;
        }
        self.do_quietly(
            checkouts::Action::Refresh,
            "Failed to refresh git state.",
            cx,
        );
    }

    pub(crate) fn discard(&self, paths: Vec<String>, cx: &mut Context<Self>) {
        let discard = checkouts::Action::Discard(paths);
        self.do_quietly(discard, "Failed to discard changes", cx);
    }

    /// Only a failure is told.
    fn do_quietly(&self, action: checkouts::Action, failed: &'static str, cx: &mut Context<Self>) {
        let running = self.checkout.run(action, cx);
        cx.spawn(async move |_, cx| {
            if let Err(why) = running.await {
                cx.update(|cx| complain(why, failed, cx));
            }
        })
        .detach();
    }

    pub(crate) fn branches(&self, cx: &mut App) -> Task<Result<Vec<String>, String>> {
        self.checkout.branches(cx)
    }

    /// The question about what is not committed is still to come. Until then it says why not.
    pub(crate) fn switch(&self, branch: &str, cx: &mut Context<Self>) {
        let switching = self.checkout.switch(branch, cx);
        cx.spawn(async move |_, cx| {
            if let Err(why) = switching.await {
                cx.update(|cx| complain(why, "Failed to switch branch", cx));
            }
        })
        .detach();
    }

    pub(crate) fn bases(&self, text: &str, cx: &mut App) -> Task<Result<Vec<String>, String>> {
        self.checkout.bases(text, cx)
    }

    pub(crate) fn set_base(&self, base: &str, cx: &mut App) -> Task<Result<(), String>> {
        self.checkout.set_base(&self.workspace, base, cx)
    }
}

/// The daemon's own words, if it has any.
pub(crate) fn complain(why: String, otherwise: &'static str, cx: &mut App) {
    let text: SharedString = match why.trim() {
        "" => otherwise.into(),
        _ => why.into(),
    };
    toast::show(Toast::error(text), cx);
}

fn ship_name(root: &str) -> String {
    format!("@paseo:changes-ship-default:{root}")
}

fn read_ship(root: &str, cx: &App) -> Ship {
    match storage(cx).read(&ship_name(root)).as_deref() {
        Some("merge") => Ship::Merge,
        _ => Ship::Request,
    }
}

const fn method(method: Method) -> MergeMethod {
    match method {
        Method::Squash => MergeMethod::Squash,
        Method::Merge => MergeMethod::Merge,
        Method::Rebase => MergeMethod::Rebase,
    }
}

/// None for what is not done in the repository.
const fn kind(action: Action) -> Option<ActionKind> {
    Some(match action {
        Action::Commit => ActionKind::Commit,
        Action::Pull => ActionKind::Pull,
        Action::Push => ActionKind::Push,
        Action::PullAndPush => ActionKind::PullAndPush,
        Action::Request => ActionKind::CreatePullRequest,
        Action::MergeRequest(how) => ActionKind::MergePullRequest(method(how)),
        Action::EnableAutoMerge(how) => ActionKind::EnableAutoMerge(method(how)),
        Action::DisableAutoMerge => ActionKind::DisableAutoMerge,
        Action::MergeBranch => ActionKind::MergeInto,
        Action::MergeFromBase => ActionKind::MergeFrom,
        Action::Archive => return None,
    })
}
