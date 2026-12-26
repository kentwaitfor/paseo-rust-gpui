//! The folders that somebody works in, for an app.

use std::collections::BTreeMap;
use std::sync::Arc;

use paseo_changes::File;
use paseo_client::checkouts::branches::{self, BranchDetail, NotSwitched, Stash};
use paseo_client::checkouts::checks::{self, About};
use paseo_client::checkouts::commit_files;
use paseo_client::checkouts::{
    self, Action, ActionKind, Activity, CheckoutStatus, Checkouts, Commits, Fetched, Part,
    Progress, PullRequestStatus, ShownCheckout,
};
use paseo_client::time::Moment;
use paseo_client::{Ask, Connection, Failure};
use paseo_protocol::{CheckoutCheckDetails, CheckoutWorktree};
use tokio::sync::mpsc::WeakUnboundedSender;
use tokio::sync::{oneshot, watch};

use crate::client::{Client, Order, Reply};

/// A folder that somebody works in. This alone asks the daemon for nothing.
#[derive(Clone)]
pub struct Checkout {
    folder: Arc<str>,
    shown: watch::Receiver<checkouts::Shown>,
    orders: WeakUnboundedSender<Order>,
}

impl Client {
    pub fn checkout(&self, folder: &str) -> Checkout {
        Checkout {
            folder: folder.into(),
            shown: self.checkouts.clone(),
            orders: self.orders.downgrade(),
        }
    }
}

impl Checkout {
    /// How it is checked out.
    pub fn status(&self) -> Watched<CheckoutStatus> {
        self.watch(Part::Status, |shown| &shown.status)
    }

    /// The pull request of its branch.
    pub fn pull_request(&self) -> Watched<PullRequestStatus> {
        self.watch(Part::PullRequest, |shown| &shown.pull_request)
    }

    /// The newest commits. Nothing comes from a daemon for which
    /// [`lists_commits`](checkouts::lists_commits) does not hold.
    pub fn commits(&self) -> Watched<Commits> {
        self.watch(Part::Commits, |shown| &shown.commits)
    }

    /// What people wrote about the pull request. This also keeps [`Checkout::pull_request`] up to
    /// date. [`Watched::to_show`] is what to draw.
    pub fn activity(&self) -> Watched<Activity> {
        self.watch(Part::Activity, |shown| &shown.activity)
    }

    /// How far its actions are, whoever started them.
    pub fn progress(&self) -> Progresses {
        Progresses(self.clone())
    }

    /// Asks again for all that somebody watches here, after something else than an action changed it.
    pub fn renew(&self) {
        let folder = Arc::clone(&self.folder);
        self.order(move |checkouts, connection, now| {
            checkouts.renew(now, connection, &folder, || {});
        });
    }

    /// The branches that it can switch to.
    pub async fn branches(&self) -> Result<Vec<String>, Failure> {
        branches::listed(&self.ask(branches::list(&self.folder)).await?.payload)
    }

    /// The branches that a new worktree can start from, and that fit a text.
    pub async fn branch_details(&self, text: &str) -> Result<Vec<BranchDetail>, Failure> {
        let question = branches::list_details(&self.folder, text);
        Ok(branches::details(&self.ask(question).await?.payload))
    }

    /// All worktrees of its repository, whoever made them. Only for a daemon for which
    /// [`lists_worktrees`](branches::lists_worktrees) holds.
    pub async fn worktrees(&self) -> Result<Vec<CheckoutWorktree>, Failure> {
        let answer = self.ask(branches::list_worktrees(&self.folder)).await?;
        branches::listed_worktrees(&answer.payload)
    }

    /// Switches to a branch. See [`Checkout::put_aside`] and [`Checkout::stash_of`] for what is
    /// not committed.
    pub async fn switch(&self, branch: &str) -> Result<(), NotSwitched> {
        let answer = self.ask(branches::switch(&self.folder, branch)).await?;
        branches::switched(&answer.payload)?;
        self.renewed().await;
        Ok(())
    }

    /// Puts everything aside that is not committed. `branch` is where it belongs.
    pub async fn put_aside(&self, branch: Option<&str>) -> Result<(), Failure> {
        let answer = self.ask(branches::put_aside(&self.folder, branch)).await?;
        branches::was_put_aside(&answer.payload)?;
        self.renewed().await;
        Ok(())
    }

    /// What was put aside on a branch.
    pub async fn stash_of(&self, branch: &str) -> Result<Option<Stash>, Failure> {
        let answer = self.ask(branches::stashes(&self.folder)).await?;
        Ok(branches::stash_of(&answer.payload, branch))
    }

    pub async fn bring_back(&self, stash: Stash) -> Result<(), Failure> {
        let answer = self.ask(branches::bring_back(&self.folder, stash)).await?;
        // Git may have changed files all the same.
        self.renewed().await;
        branches::was_brought_back(&answer.payload)
    }

    /// What a commit changed in a file. `None` if the daemon has no text to show, and
    /// [`file_without_text`](paseo_changes::file_without_text) is what to show then. This stays the
    /// same for good, but a failure and `None` may not.
    pub async fn file_in_commit(&self, sha: &str, path: &str) -> Result<Option<File>, Failure> {
        let question = commit_files::file(&self.folder, sha, path);
        let answer = self.ask(question).await?;
        Ok(commit_files::changed(&answer.payload)?.map(paseo_changes::file))
    }

    /// More about a check, or about a pipeline and its jobs. `None` if it is gone. Only for a
    /// daemon that can tell it, see [`Telling`](checks::Telling).
    pub async fn tell_check(&self, about: &About) -> Result<Option<CheckoutCheckDetails>, Failure> {
        if about.asks_older {
            let answer = self.ask(about.ask_older(&self.folder)).await?;
            checks::told_by_older(answer.payload.clone())
        } else {
            let answer = self.ask(about.ask(&self.folder)).await?;
            checks::told(answer.payload.clone())
        }
    }

    /// Whole references that fit a text, and can be the base of its workspace. Only for a daemon
    /// for which [`sets_base`](branches::sets_base) holds.
    pub async fn bases(&self, text: &str) -> Result<Vec<String>, Failure> {
        let question = branches::list_bases(&self.folder, text);
        branches::listed(&self.ask(question).await?.payload)
    }

    /// Gives its workspace another base, which is one of [`Checkout::bases`].
    pub async fn set_base(&self, workspace_id: &str, base: &str) -> Result<(), Failure> {
        let answer = self.ask(branches::set_base(workspace_id, base)).await?;
        branches::base_was_set(&answer.payload)?;
        self.renewed().await;
        Ok(())
    }

    /// Waits until it is done and all that somebody watches here is up to date. If the same action
    /// runs already, this waits for that one instead.
    pub async fn run(&self, action: Action) -> Result<(), Failure> {
        let (done, outcome) = oneshot::channel();
        let folder = Arc::clone(&self.folder);
        self.order(move |checkouts, connection, now| {
            checkouts.run(now, connection, &folder, action, move |outcome| {
                let _ = done.send(outcome);
            });
        });
        // It only goes unanswered if nothing runs the client any more.
        outcome.await.unwrap_or(Err(Failure::Closed))
    }

    /// Waits until all that somebody watches here is up to date.
    async fn renewed(&self) {
        let (over, is_over) = oneshot::channel();
        let folder = Arc::clone(&self.folder);
        self.order(move |checkouts, connection, now| {
            checkouts.renew(now, connection, &folder, move || {
                let _ = over.send(());
            });
        });
        // If the client is closed, nothing is left to wait for.
        let _ = is_over.await;
    }

    async fn ask<A: Ask>(&self, asked: A) -> Result<Reply<A>, Failure> {
        let (answered, answer) = oneshot::channel();
        if let Some(orders) = self.orders.upgrade() {
            let _ = orders.send(Order::Ask(asked.into(), answered));
        }
        // It only goes unanswered if nothing runs the client any more.
        let answer = answer.await.unwrap_or(Err(Failure::Closed));
        answer.map(Reply::new)
    }

    fn watch<T>(&self, part: Part, of: fn(&ShownCheckout) -> &Fetched<T>) -> Watched<T> {
        let folder = Arc::clone(&self.folder);
        self.order(move |checkouts, connection, now| {
            checkouts.watch(now, connection, &folder, part);
        });
        Watched {
            checkout: self.clone(),
            part,
            of,
        }
    }

    fn order(&self, act: impl FnOnce(&mut Checkouts, &mut Connection, Moment) + Send + 'static) {
        if let Some(orders) = self.orders.upgrade() {
            let _ = orders.send(Order::WithCheckouts(Box::new(act)));
        }
    }

    /// Waits until this part of what there is to see is another one. `None` if the client is closed.
    async fn changed<V: PartialEq>(&mut self, see: impl Fn(&ShownCheckout) -> V) -> Option<V> {
        let folder = &self.folder;
        let see = |shown: &checkouts::Shown| {
            let nothing = ShownCheckout::default();
            see(shown.get(folder).map_or(&nothing, |shown| shown))
        };
        let before = see(&self.shown.borrow_and_update());
        loop {
            self.shown.changed().await.ok()?;
            let now = see(&self.shown.borrow_and_update());
            if now != before {
                return Some(now);
            }
        }
    }
}

/// A part of what is known of a folder. The client keeps it up to date until this is dropped.
pub struct Watched<T> {
    checkout: Checkout,
    part: Part,
    of: fn(&ShownCheckout) -> &Fetched<T>,
}

impl<T: Clone + PartialEq> Watched<T> {
    pub fn shown(&self) -> Fetched<T> {
        let all = self.checkout.shown.borrow();
        all.get(&self.checkout.folder)
            .map(|shown| (self.of)(shown).clone())
            .unwrap_or_default()
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Fetched<T>> {
        let of = self.of;
        self.checkout.changed(|shown| of(shown).clone()).await
    }
}

impl Watched<Activity> {
    /// See [`ShownCheckout::activity_to_show`].
    pub fn to_show(&self) -> Option<Arc<Activity>> {
        let all = self.checkout.shown.borrow();
        let shown = all.get(&self.checkout.folder)?;
        shown.activity_to_show().cloned()
    }
}

impl<T> Drop for Watched<T> {
    fn drop(&mut self) {
        let (folder, part) = (Arc::clone(&self.checkout.folder), self.part);
        self.checkout
            .order(move |checkouts, _, now| checkouts.unwatch(now, &folder, part));
    }
}

/// How far the actions in a folder are.
pub struct Progresses(Checkout);

impl Progresses {
    pub fn of(&self, action: ActionKind) -> Progress {
        let all = self.0.shown.borrow();
        let shown = all.get(&self.0.folder);
        shown.map_or(Progress::Idle, |shown| shown.progress(action))
    }

    /// Those that are not idle.
    pub fn shown(&self) -> BTreeMap<ActionKind, Progress> {
        let all = self.0.shown.borrow();
        let shown = all.get(&self.0.folder);
        shown.map(|shown| shown.actions.clone()).unwrap_or_default()
    }

    /// Waits until one of them is further. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<()> {
        self.0.changed(|shown| shown.actions.clone()).await?;
        Some(())
    }
}
