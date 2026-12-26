//! What somebody is asked before a branch is switched or changes are lost.

use std::rc::Rc;

use gpui::{App, AsyncWindowContext, SharedString, Task, Window};
use paseo_ui::question::{self, Question};
use paseo_ui::toast::{self, Toast};

/// Why an action failed, as it is shown.
pub type Failure = SharedString;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotSwitched {
    /// Something is not committed, and would be in the way.
    Uncommitted(Failure),
    Failed(Failure),
}

/// Does what the answers ask for, in the folder of a workspace.
pub trait Switches: 'static {
    /// Changes that were put aside.
    type Stash;

    fn switch(&self, branch: &str, cx: &mut App) -> Task<Result<(), NotSwitched>>;

    /// Puts everything aside that is not committed. `branch` is where it belongs.
    fn put_aside(&self, branch: Option<&str>, cx: &mut App) -> Task<Result<(), Failure>>;

    /// What was put aside on a branch.
    fn stash_of(&self, branch: &str, cx: &mut App) -> Task<Result<Option<Self::Stash>, Failure>>;

    fn bring_back(&self, stash: Self::Stash, cx: &mut App) -> Task<Result<(), Failure>>;
}

/// Switches from one branch to another. It asks whether to put changes aside that are in the way, or else whether to
/// bring back what was put aside there.
pub fn switch_branch(
    folder: Rc<impl Switches>,
    from: Option<String>,
    to: String,
    window: &mut Window,
    cx: &mut App,
) {
    if from.as_ref() == Some(&to) {
        return;
    }
    let work = async move |cx: &mut AsyncWindowContext| {
        if let Err(Some(failure)) = switch(&*folder, from.as_deref(), &to, cx).await {
            tell(Toast::error(failure), cx);
        }
    };
    window.spawn(cx, work).detach();
}

/// Stops with a failure that has to be told, or without one if nothing more is to do.
async fn switch(
    folder: &impl Switches,
    from: Option<&str>,
    to: &str,
    cx: &mut AsyncWindowContext,
) -> Result<(), Option<Failure>> {
    let switching = cx.update(|_, cx| folder.switch(to, cx)).map_err(|_| None)?;
    match switching.await {
        Ok(()) => return offer_stash(folder, to, cx).await,
        Err(NotSwitched::Failed(failure)) => return Err(Some(failure)),
        Err(NotSwitched::Uncommitted(_)) => {}
    }
    let question = Question::new(
        "Uncommitted changes",
        "You have uncommitted changes. Stash them before switching branches?",
        "Stash & Switch",
    );
    if !ask(question, cx).await {
        return Ok(());
    }
    let aside = cx.update(|_, cx| folder.put_aside(from, cx));
    aside.map_err(|_| None)?.await.map_err(Some)?;
    let switching = cx.update(|_, cx| folder.switch(to, cx)).map_err(|_| None)?;
    switching.await.map_err(|failure| match failure {
        NotSwitched::Uncommitted(failure) | NotSwitched::Failed(failure) => Some(failure),
    })
}

async fn offer_stash(
    folder: &impl Switches,
    branch: &str,
    cx: &mut AsyncWindowContext,
) -> Result<(), Option<Failure>> {
    let stash = cx.update(|_, cx| folder.stash_of(branch, cx));
    // It can still be brought back after the next switch, so a failure is not told.
    let Ok(Some(stash)) = stash.map_err(|_| None)?.await else {
        return Ok(());
    };
    let question = Question::new(
        "Restore stashed changes?",
        "This branch has stashed changes from a previous session. Would you like to restore them?",
        "Restore",
    );
    if ask(question.no("Later"), cx).await {
        let back = cx.update(|_, cx| folder.bring_back(stash, cx));
        back.map_err(|_| None)?.await.map_err(Some)?;
        tell(Toast::new("Stashed changes restored"), cx);
    }
    Ok(())
}

async fn ask(question: Question, cx: &mut AsyncWindowContext) -> bool {
    match cx.update(|window, cx| question::ask(question, window, cx)) {
        Ok(answer) => answer.await,
        // The window is gone.
        Err(_) => false,
    }
}

fn tell(toast: Toast, cx: &mut AsyncWindowContext) {
    cx.update(|_, cx| toast::show(toast, cx)).ok();
}

/// Asks whether the changes to a file may be lost, and does that. A failure is told.
pub fn discard_changes(
    path: &str,
    discard: impl AsyncFnOnce(&mut AsyncWindowContext) -> Result<(), Failure> + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let question = Question::new(
        "Discard changes?",
        format!("Changes to \"{path}\" will be permanently discarded."),
        "Discard",
    );
    let work = async move |cx: &mut AsyncWindowContext| {
        if ask(question, cx).await
            && let Err(failure) = discard(cx).await
        {
            tell(Toast::error(failure), cx);
        }
    };
    window.spawn(cx, work).detach();
}
