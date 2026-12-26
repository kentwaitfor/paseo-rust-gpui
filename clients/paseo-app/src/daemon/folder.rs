//! The folder of a workspace: what is in it, and how it is checked out.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, Task};
use paseo_changes::{File, Wish};
use paseo_client::checkouts::Action;
use paseo_client::checkouts::branches::{NotSwitched, Stash};
use paseo_client::checkouts::checks::About;
use paseo_client::files::folders::{Change, Folders, Found, Listed, NotChanged};
use paseo_network::{ChangesWishes, Client, WorkspaceFolders};
use paseo_protocol::CheckoutCheckDetails;
use paseo_screens::{Checkout, FromCheckout, Hear, Look, Tree};

use super::why;

/// Everything that comes from one folder goes to the same place.
struct Heard<T>(Rc<RefCell<Hear<T>>>);

impl<T> Clone for Heard<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Heard<T> {
    fn new(hear: Hear<T>) -> Self {
        Self(Rc::new(RefCell::new(hear)))
    }

    fn tell(&self, news: T, cx: &mut App) {
        (self.0.borrow_mut())(news, cx);
    }
}

pub(super) struct ShownTree {
    folders: WorkspaceFolders,
    heard: Heard<Folders>,
    _hearing: Task<()>,
}

impl ShownTree {
    pub(super) fn new(client: &Client, workspace: &str, hear: Hear<Folders>, cx: &mut App) -> Self {
        let folders = client.folders(workspace);
        let heard = Heard::new(hear);
        let (mut news, own) = (folders.clone(), heard.clone());
        let hearing = cx.spawn(async move |cx| {
            loop {
                let folders = news.changed().await;
                cx.update(|cx| own.tell(folders, cx));
            }
        });
        Self {
            folders,
            heard,
            _hearing: hearing,
        }
    }

    /// The folders are told before the answer, because the answer is about them.
    fn answer<T: 'static>(
        &self,
        asked: impl Future<Output = T> + 'static,
        cx: &mut App,
    ) -> Task<T> {
        let (folders, heard) = (self.folders.clone(), self.heard.clone());
        cx.spawn(async move |cx| {
            let answer = asked.await;
            cx.update(|cx| heard.tell(folders.shown(), cx));
            answer
        })
    }
}

impl Tree for ShownTree {
    fn list(&self, folder: &str, cx: &mut App) -> Task<Listed> {
        let (folders, folder) = (self.folders.clone(), folder.to_owned());
        self.answer(async move { folders.list(&folder).await }, cx)
    }

    fn forget_all_but(&self, folders: Vec<String>) {
        self.folders.forget_all_but(folders);
    }

    fn change(&self, change: Change, cx: &mut App) -> Task<Result<String, NotChanged>> {
        let folders = self.folders.clone();
        self.answer(async move { folders.change(&change).await }, cx)
    }

    fn search(&self, text: &str, at_most: u32, cx: &mut App) -> Task<Result<Vec<Found>, String>> {
        let (folders, text) = (self.folders.clone(), text.to_owned());
        cx.spawn(async move |_| folders.search(&text, at_most).await.map_err(why))
    }
}

pub(super) struct ShownCheckout {
    client: Client,
    folder: String,
    checkout: paseo_network::Checkout,
    heard: Heard<FromCheckout>,
    seen: RefCell<Seen>,
    _hearing: [Task<()>; 3],
}

/// What only comes while somebody looks.
#[derive(Default)]
struct Seen {
    look: Option<Look>,
    /// It goes on after nobody looks any more, but then it rests.
    changes: Option<(ChangesWishes, Task<()>)>,
    commits: Option<Task<()>>,
    activity: Option<Task<()>>,
}

/// Tells a part of a checkout now and whenever it changes, for as long as the task is kept.
macro_rules! follow {
    ($watched:expr, $news:expr, $heard:expr, $cx:expr) => {{
        let (mut watched, heard) = ($watched, $heard.clone());
        $cx.spawn(async move |cx| {
            let first = watched.shown();
            cx.update(|cx| heard.tell($news(first), cx));
            while let Some(now) = watched.changed().await {
                cx.update(|cx| heard.tell($news(now), cx));
            }
        })
    }};
}

impl ShownCheckout {
    pub(super) fn new(
        client: &Client,
        folder: &str,
        hear: Hear<FromCheckout>,
        cx: &mut App,
    ) -> Self {
        let checkout = client.checkout(folder);
        let heard = Heard::new(hear);
        let (mut progress, own) = (checkout.progress(), heard.clone());
        let hearing = [
            follow!(checkout.status(), FromCheckout::Status, heard, cx),
            follow!(
                checkout.pull_request(),
                FromCheckout::PullRequest,
                heard,
                cx
            ),
            cx.spawn(async move |cx| {
                while progress.changed().await.is_some() {
                    let shown = FromCheckout::Progress(progress.shown());
                    cx.update(|cx| own.tell(shown, cx));
                }
            }),
        ];
        Self {
            client: client.clone(),
            folder: folder.to_owned(),
            checkout,
            heard,
            seen: RefCell::default(),
            _hearing: hearing,
        }
    }

    fn wish(&self, look: Look, is_active: bool) -> Wish {
        Wish {
            folder: self.folder.clone(),
            comparison: look.comparison,
            ignores_spaces: look.ignores_spaces,
            is_active,
        }
    }
}

impl Checkout for ShownCheckout {
    fn look(&self, at: Option<Look>, cx: &mut App) {
        let mut seen = self.seen.borrow_mut();
        let Some(look) = at else {
            if let (Some(last), Some((wishes, _))) = (seen.look.take(), &seen.changes) {
                wishes.set(self.wish(last, false));
            }
            return;
        };
        if seen.look == Some(look) {
            return;
        }
        seen.look = Some(look);
        let wish = self.wish(look, true);
        match &seen.changes {
            Some((wishes, _)) => wishes.set(wish),
            None => {
                let changes = self.client.changes(wish);
                let wishes = changes.wishes();
                let following = follow!(changes, FromCheckout::Changes, self.heard, cx);
                seen.changes = Some((wishes, following));
            }
        }
    }

    fn list_commits(&self, wants: bool, cx: &mut App) {
        let following = &mut self.seen.borrow_mut().commits;
        if !wants {
            *following = None;
        } else if following.is_none() {
            let commits = self.checkout.commits();
            *following = Some(follow!(commits, FromCheckout::Commits, self.heard, cx));
        }
    }

    fn follow_activity(&self, wants: bool, cx: &mut App) {
        let following = &mut self.seen.borrow_mut().activity;
        if !wants {
            *following = None;
        } else if following.is_none() {
            let (mut activity, heard) = (self.checkout.activity(), self.heard.clone());
            *following = Some(cx.spawn(async move |cx| {
                let mut now = activity.shown();
                loop {
                    let news = FromCheckout::Activity(now, activity.to_show());
                    cx.update(|cx| heard.tell(news, cx));
                    match activity.changed().await {
                        Some(next) => now = next,
                        None => return,
                    }
                }
            }));
        }
    }

    fn tell_check(
        &self,
        about: About,
        cx: &mut App,
    ) -> Task<Result<Option<CheckoutCheckDetails>, String>> {
        let checkout = self.checkout.clone();
        cx.spawn(async move |_| checkout.tell_check(&about).await.map_err(why))
    }

    fn file_in_commit(
        &self,
        sha: &str,
        path: &str,
        cx: &mut App,
    ) -> Task<Result<Option<File>, String>> {
        let checkout = self.checkout.clone();
        let (sha, path) = (sha.to_owned(), path.to_owned());
        cx.spawn(async move |_| checkout.file_in_commit(&sha, &path).await.map_err(why))
    }

    fn run(&self, action: Action, cx: &mut App) -> Task<Result<(), String>> {
        let checkout = self.checkout.clone();
        cx.spawn(async move |_| checkout.run(action).await.map_err(why))
    }

    fn branches(&self, cx: &mut App) -> Task<Result<Vec<String>, String>> {
        let checkout = self.checkout.clone();
        cx.spawn(async move |_| checkout.branches().await.map_err(why))
    }

    fn switch(&self, branch: &str, cx: &mut App) -> Task<Result<(), NotSwitched>> {
        let (checkout, branch) = (self.checkout.clone(), branch.to_owned());
        cx.spawn(async move |_| checkout.switch(&branch).await)
    }

    fn put_aside(&self, branch: Option<&str>, cx: &mut App) -> Task<Result<(), String>> {
        let (checkout, branch) = (self.checkout.clone(), branch.map(String::from));
        cx.spawn(async move |_| checkout.put_aside(branch.as_deref()).await.map_err(why))
    }

    fn stash_of(&self, branch: &str, cx: &mut App) -> Task<Result<Option<Stash>, String>> {
        let (checkout, branch) = (self.checkout.clone(), branch.to_owned());
        cx.spawn(async move |_| checkout.stash_of(&branch).await.map_err(why))
    }

    fn bring_back(&self, stash: Stash, cx: &mut App) -> Task<Result<(), String>> {
        let checkout = self.checkout.clone();
        cx.spawn(async move |_| checkout.bring_back(stash).await.map_err(why))
    }

    fn bases(&self, text: &str, cx: &mut App) -> Task<Result<Vec<String>, String>> {
        let (checkout, text) = (self.checkout.clone(), text.to_owned());
        cx.spawn(async move |_| checkout.bases(&text).await.map_err(why))
    }

    fn set_base(&self, workspace_id: &str, base: &str, cx: &mut App) -> Task<Result<(), String>> {
        let checkout = self.checkout.clone();
        let (workspace, base) = (workspace_id.to_owned(), base.to_owned());
        cx.spawn(async move |_| checkout.set_base(&workspace, &base).await.map_err(why))
    }
}
