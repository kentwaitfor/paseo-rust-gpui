//! The repository of the open workspace: what the daemon tells of it, and what the user does with it.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, EventEmitter, SharedString, Subscription, Task, Window};
use paseo_changes::{Checkout as Seen, Commits, Comparison, Diff, File, Place};
use paseo_changes_view::asking::{self, Switches};
use paseo_changes_view::{GitButton, GitButtonStyle, GitEvent, Status, Told};
use paseo_client::checkouts::branches::{NotSwitched, Stash};
use paseo_client::checkouts::checks::About;
use paseo_client::checkouts::{
    self, ActionKind, Activity, CheckoutStatus, Fetched, MergeMethod, PullRequestStatus,
};
use paseo_git_actions::{
    Action, Actions, Archiving, Forge, Hosting, Method, Progress, Repository as State, Ship,
    SignIn, Situation,
};
use paseo_protocol::CheckoutCheckDetails;
use paseo_pull_request::PullRequest;
use paseo_pull_request_view::Shown;
use paseo_references::{Page, Place as Open, page};
use paseo_ui::leaving;
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};

use crate::daemon::{Can, Checkout, Daemon, FromCheckout, Look};

/// How long it says why something can't be done.
const REFUSAL_STAYS: std::time::Duration = std::time::Duration::from_millis(3200);

/// The user wants to archive the workspace.
pub(crate) struct ToArchive;

impl EventEmitter<ToArchive> for Repository {}

/// What was there before stays as long as nothing else came.
fn replace<T>(before: &mut Fetched<T>, mut now: Fetched<T>) {
    now.value = now.value.or_else(|| before.value.take());
    *before = now;
}

/// Who sees what of a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Watcher {
    Explorer,
    /// Several tabs can show them.
    Tab(usize),
    /// Only needs to know which commits there are.
    Commit,
    /// The panel of the pull request.
    Request,
}

/// What the daemon said last about a folder.
#[derive(Default)]
pub(crate) struct Said {
    status: Option<Arc<CheckoutStatus>>,
    request: Option<Arc<PullRequestStatus>>,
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
    /// What people wrote about the pull request, and what of it to show.
    activity: (Fetched<Activity>, Option<Arc<Activity>>),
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
            activity: (Fetched::default(), None),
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

    pub(crate) fn said(&self) -> Said {
        Said {
            status: self.status.value.clone(),
            request: self.request.value.clone(),
        }
    }

    /// Shows this until the daemon says something newer.
    pub(crate) fn recall(&mut self, said: Said, cx: &mut Context<Self>) {
        self.status.value = said.status;
        self.request.value = said.request;
        self.show(cx);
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
        let shows_changes =
            |watcher: &Watcher| matches!(watcher, Watcher::Explorer | Watcher::Tab(_));
        let lists_commits = |watcher: &Watcher| *watcher != Watcher::Request;
        let look = Look {
            comparison: self.comparison,
            ignores_spaces: self.ignores_spaces,
        };
        let look = self.watchers.iter().any(shows_changes).then_some(look);
        self.checkout.look(look, cx);
        let lists_commits = self.watchers.iter().any(lists_commits);
        self.checkout.list_commits(lists_commits, cx);
        let sees_request = self.watchers.contains(&Watcher::Request);
        self.checkout.follow_activity(sees_request, cx);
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
            FromCheckout::Status(status) => replace(&mut self.status, status),
            FromCheckout::PullRequest(request) => replace(&mut self.request, request),
            FromCheckout::Commits(commits) => self.commits = commits,
            FromCheckout::Activity(activity, shown) => self.activity = (activity, shown),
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

    /// What the tab of the pull request says. `None` before the first answer.
    pub(crate) fn request_title(&self) -> Option<String> {
        match self.read_request(None, 0.) {
            Some(request) => Some(request.number.0.to_string()),
            None if self.request.is_first() => None,
            None => Some("Pull request".into()),
        }
    }

    pub(crate) fn has_request(&self) -> bool {
        let request = self.request.value.as_deref();
        let request = request.and_then(|told| told.pull_request.as_ref());
        request.is_some_and(|said| !said.url.trim().is_empty() || said.number.is_some())
    }

    fn read_request(&self, activity: Option<&Activity>, now_ms: f64) -> Option<PullRequest> {
        let told = self.request.value.as_deref()?.pull_request.as_ref()?;
        let messages = activity.map_or(&[][..], |activity| &activity.items);
        PullRequest::read(self.hosting().forge, told, messages, now_ms)
    }

    /// Everything for the panel of the pull request, except for the jobs of its pipeline.
    pub(crate) fn told_request(&self, now_ms: f64) -> paseo_pull_request_view::Told {
        let (activity, to_show) = &self.activity;
        let told = self.request.value.as_deref();
        let has_failed =
            self.request.failure.is_some() || told.is_some_and(|told| told.error.is_some());
        let shown = match self.read_request(to_show.as_deref(), now_ms) {
            Some(request) => Shown::Request {
                request: Arc::new(request),
                waits_for_messages: activity.is_first() && to_show.is_none(),
            },
            None if has_failed => Shown::Failed,
            None if self.request.is_first() => Shown::Loading,
            None => Shown::Nothing,
        };
        paseo_pull_request_view::Told {
            shown,
            refreshes: self.can.refresh.then_some(self.is_refreshing()),
            ..Default::default()
        }
    }

    /// The page of a file of the workspace at its host, or else of the branch.
    pub(crate) fn page(&self, folder: &str, file: Option<&Open>) -> Option<Page> {
        let told = self.request.value.as_deref();
        // As in Paseo, a daemon that names no host means this one.
        let forge = told.map(|told| {
            let named = told.forge.as_deref().filter(|forge| !forge.is_empty());
            named.unwrap_or("github")
        });
        page(self.status.value.as_deref()?, forge, folder, file)
    }

    pub(crate) fn is_on_github(&self) -> bool {
        self.hosting().forge == Forge::GitHub
    }

    fn is_refreshing(&self) -> bool {
        self.progress_of(ActionKind::Refresh) == checkouts::Progress::Running
    }

    pub(crate) fn tell_check(
        &self,
        about: About,
        cx: &mut App,
    ) -> Task<Result<Option<CheckoutCheckDetails>, String>> {
        self.checkout.tell_check(about, cx)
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
        Told {
            status,
            diff: self.diff.clone(),
            refreshes: self.can.refresh.then_some(self.is_refreshing()),
            hosting: self.hosting(),
            commits: match self.can.list_commits {
                true => Commits::from(&self.commits),
                false => Commits::Unsupported,
            },
            is_offline: !self.is_connected,
            sets_base: self.can.set_base,
            ..Told::default()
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
            // It is a page of the forge.
            let _ = leaving::open(&request.url, cx);
            return;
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
        if self.is_refreshing() {
            return;
        }
        self.do_quietly(
            checkouts::Action::Refresh,
            "Failed to refresh git state.",
            cx,
        );
    }

    pub(crate) fn discard(&self, paths: Vec<String>, cx: &mut App) -> Task<Result<(), String>> {
        self.checkout.run(checkouts::Action::Discard(paths), cx)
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

    /// Asks about what is not committed or was put aside, and tells what goes wrong.
    pub(crate) fn switch(&self, to: &str, window: &mut Window, cx: &mut App) {
        let git = self.status.value.as_ref();
        let from = git.and_then(|status| Seen::from(&**status).git?.branch);
        let folder = Rc::new(Branches(self.checkout.clone()));
        asking::switch_branch(folder, from, to.to_owned(), window, cx);
    }

    pub(crate) fn bases(&self, text: &str, cx: &mut App) -> Task<Result<Vec<String>, String>> {
        self.checkout.bases(text, cx)
    }

    pub(crate) fn set_base(&self, base: &str, cx: &mut App) -> Task<Result<(), String>> {
        self.checkout.set_base(&self.workspace, base, cx)
    }
}

struct Branches(Rc<dyn Checkout>);

impl Switches for Branches {
    type Stash = Stash;

    fn switch(&self, branch: &str, cx: &mut App) -> Task<Result<(), asking::NotSwitched>> {
        let switching = self.0.switch(branch, cx);
        cx.spawn(async move |_| {
            switching.await.map_err(|not| match not {
                NotSwitched::Uncommitted(why) => {
                    asking::NotSwitched::Uncommitted(why.to_string().into())
                }
                NotSwitched::Failed(why) => asking::NotSwitched::Failed(why.to_string().into()),
            })
        })
    }

    fn put_aside(&self, branch: Option<&str>, cx: &mut App) -> Task<Result<(), SharedString>> {
        told(self.0.put_aside(branch, cx), cx)
    }

    fn stash_of(&self, branch: &str, cx: &mut App) -> Task<Result<Option<Stash>, SharedString>> {
        told(self.0.stash_of(branch, cx), cx)
    }

    fn bring_back(&self, stash: Stash, cx: &mut App) -> Task<Result<(), SharedString>> {
        told(self.0.bring_back(stash, cx), cx)
    }
}

fn told<T: 'static>(answer: Task<Result<T, String>>, cx: &App) -> Task<Result<T, SharedString>> {
    cx.spawn(async move |_| answer.await.map_err(SharedString::from))
}

/// The daemon's own words, if it has any.
pub(crate) fn words(why: String, otherwise: &'static str) -> SharedString {
    match why.trim() {
        "" => otherwise.into(),
        _ => why.into(),
    }
}

pub(crate) fn complain(why: String, otherwise: &'static str, cx: &mut App) {
    toast::show(Toast::error(words(why, otherwise)), cx);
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
