//! Lets a small model write a commit message or the text of a pull request.

use paseo_core::asking::ask_again;
use paseo_core::git::wording::{self, Changes, PullRequestText, Style};

use super::Daemon;
use super::naming::{helpers_in, instructions, looks_at_one_in, own_instructions};
use crate::adapters::git::diffs::{self, From, Sides, To, Unread, whole};
use crate::agents::Question;

/// A message for a commit of everything that changed. `looks_at` is the agent on the user's screen.
pub async fn message(daemon: &Daemon, cwd: &str, looks_at: Option<&str>) -> Result<String, Unread> {
    let kind = Kind {
        title: "Commit generator",
        style: "commitMessage",
        ask: wording::ask_for_message,
        read: wording::read_message,
    };
    let since_last = Sides {
        from: From::Commit("HEAD".into()),
        to: To::Folder,
        are_spaces_ignored: false,
    };
    let written = kind.write(daemon, cwd, looks_at, Some(&since_last)).await?;
    Ok(written.unwrap_or_else(|| wording::USUAL_MESSAGE.into()))
}

/// The text of a pull request for everything that was committed since `base`, or else since the main branch.
pub async fn pull_request(
    daemon: &Daemon,
    cwd: &str,
    looks_at: Option<&str>,
    base: Option<&str>,
) -> Result<PullRequestText, Unread> {
    let kind = Kind {
        title: "PR generator",
        style: "pullRequest",
        ask: wording::ask_for_pull_request,
        read: wording::read_pull_request,
    };
    let since_base = diffs::base(cwd, base, daemon.workspaces.all_worktrees())
        .await?
        .map(|base| Sides {
            from: From::Split(base),
            to: To::Commit("HEAD".into()),
            are_spaces_ignored: false,
        });
    let written = kind.write(daemon, cwd, looks_at, since_base.as_ref());
    Ok(written.await?.unwrap_or_else(PullRequestText::usual))
}

struct Kind<T> {
    title: &'static str,
    /// What `paseo.json` calls it.
    style: &'static str,
    ask: fn(&Changes, &Style) -> String,
    read: fn(&str) -> Result<T, Vec<String>>,
}

impl<T> Kind<T> {
    async fn write(
        self,
        daemon: &Daemon,
        cwd: &str,
        looks_at: Option<&str>,
        sides: Option<&Sides>,
    ) -> Result<Option<T>, Unread> {
        let changes = match sides {
            Some(sides) => whole(cwd, sides).await?,
            None => Changes::default(),
        };
        let [own] = own_instructions(daemon, cwd, [self.style]).await;
        let style = Style {
            own,
            everywhere: instructions(daemon),
        };
        let current = looks_at_one_in(daemon, looks_at, cwd).await;
        let helpers = helpers_in(daemon, cwd, current.as_ref()).await;
        let question = Question {
            title: self.title,
            text: (self.ask)(&changes, &style),
            read: &self.read,
            again: &ask_again,
        };
        Ok(daemon.agents.ask(&helpers, cwd, question).await)
    }
}
