//! Asks GitLab through the user's own `glab`. It handles the sign-in, and its tokens stay with it.

use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use paseo_core::git::{Fork, Offered, OfferedAt, Source};
use paseo_core::pull_requests::{
    Access, Action, Allowed, CheckDetails, Method, NewRequest, NoTimeline, PullRequest, Search,
    Timeline,
};
use paseo_core::remotes::{HostKind, ProjectPath, Repository};
use paseo_core::tickets::{Kind, Ticket};
use serde::de::DeserializeOwned;

use super::host_program::{HostProgram, opened, says_any};
use super::patience::Patience;
use super::program::Launch;
use crate::code_hosts::{
    AskedCheck, CodeHost, Failure, Opened, Place, SearchRules, Tool, Watching,
};

mod finding;
mod pipelines;
mod reading;
mod tickets;
mod watching;
mod writing;

const TOOL: Tool = Tool {
    brand: "GitLab",
    name: "glab",
};
/// For a question that only finds out what a host is.
const SHORT: Duration = Duration::from_secs(10);

pub struct GitLab {
    program: HostProgram,
    /// Only for the regular looks at what agents watch.
    patience: Patience,
}

impl Default for GitLab {
    fn default() -> Self {
        Self {
            program: HostProgram {
                tool: TOOL,
                launch: Launch::new("glab", None, Default::default()),
                env: &[("GIT_TERMINAL_PROMPT", "0"), ("GLAB_CHECK_UPDATE", "0")],
                is_about_the_sign_in,
                secrets: &[],
            },
            patience: Patience::default(),
        }
    }
}

impl GitLab {
    async fn run(&self, place: &Place, args: &[&str]) -> Result<String, Failure> {
        self.program.call(args).within(&place.folder).run().await
    }

    async fn ask<T: DeserializeOwned>(&self, place: &Place, args: &[&str]) -> Result<T, Failure> {
        self.program.read(&self.run(place, args).await?, "")
    }

    async fn open(&self, place: &Place, new: &NewRequest) -> Result<Opened, Failure> {
        let args = [
            "mr",
            "create",
            "--title",
            &new.title,
            "--description",
            &new.body,
            "--source-branch",
            &new.head,
            "--target-branch",
            &new.base,
            "--yes",
        ];
        let printed = self.run(place, &args).await?;
        opened(&printed, "/merge_requests/").ok_or_else(|| {
            let nothing = "GitLab merge request was created but no URL was returned by glab";
            Failure::Useless(nothing.into())
        })
    }

    async fn act(&self, place: &Place, allowed: Allowed) -> Result<(), Failure> {
        let number = allowed.number().to_string();
        let (when, method) = match allowed.action() {
            // Without this, `glab` would wait for a pipeline that runs.
            Action::Merge(method) => ("--auto-merge=false", method),
            Action::MergeWhenReady(method) => ("--auto-merge", method),
            Action::DoNotMerge => {
                // `glab mr merge` could only merge it at once.
                let path = format!(
                    "projects/:fullpath/merge_requests/{number}/cancel_merge_when_pipeline_succeeds"
                );
                let args = ["api", "--method", "POST", &path];
                return self.run(place, &args).await.map(drop);
            }
        };
        let mut args = vec!["mr", "merge", &number, when, "--yes"];
        args.extend(match method {
            Method::Merge => None,
            Method::Squash => Some("--squash"),
            Method::Rebase => Some("--rebase"),
        });
        self.run(place, &args).await.map(drop)
    }

    async fn offered(&self, place: &Place, number: u64) -> Result<Offered, Failure> {
        let found = self.merge_request(place, number).await?;
        let fork = found.is_from_a_fork()?.then_some(());
        let untrusted = fork.map(|()| {
            let shown = Fork::shown(None, None);
            let source = Source::of_pull_request(HostKind::GitLab.id(), found.iid, &shown);
            source.ok_or_else(|| Failure::Useless("Merge request not found".into()))
        });
        let references = [
            format!("refs/merge-requests/{}/head", found.iid),
            format!("refs/heads/{}", found.source_branch),
        ];
        let at = references.map(|reference| OfferedAt {
            remote: "origin".into(),
            reference,
        });
        Ok(Offered {
            number: found.iid,
            head: found.source_branch,
            base: found.target_branch,
            at: at.into(),
            untrusted: untrusted.transpose()?,
            fork: fork.map(|()| Fork {
                owner: None,
                address: None,
                keeps_name: true,
            }),
            has_branch: true,
        })
    }
}

impl CodeHost for GitLab {
    fn recognize<'a>(&'a self, host: &'a str) -> BoxFuture<'a, Option<HostKind>> {
        async move {
            let call = self.program.call(&sign_in_on(host));
            let ran = call.quietly().limit(SHORT).run().await;
            ran.ok().map(|_| HostKind::GitLab)
        }
        .boxed()
    }

    /// `glab` does not say what is wrong, so Paseo does not tell it either.
    fn sign_in<'a>(&'a self, place: &'a Place) -> BoxFuture<'a, Result<(), Option<Access>>> {
        async move {
            let origin = place.origin.as_ref().ok_or(None)?;
            let call = self.program.call(&sign_in_on(&origin.host));
            let call = call.within(&place.folder).quietly();
            call.run().await.map(drop).map_err(|_| None)
        }
        .boxed()
    }

    fn pull_request<'a>(
        &'a self,
        place: &'a Place,
        search: &'a Search,
    ) -> BoxFuture<'a, Result<Option<PullRequest>, Failure>> {
        async {
            match self.find(place, search).await {
                Err(failure)
                    if failure.says("no merge request")
                        || failure.says("no open merge request") =>
                {
                    Ok(None)
                }
                found => found,
            }
        }
        .boxed()
    }

    fn parent<'a>(
        &'a self,
        place: &'a Place,
    ) -> BoxFuture<'a, Result<Option<ProjectPath>, Failure>> {
        async {
            let project = self.project(place).await?;
            Ok(project.and_then(|project| project.parent()))
        }
        .boxed()
    }

    fn open<'a>(
        &'a self,
        place: &'a Place,
        new: &'a NewRequest,
    ) -> BoxFuture<'a, Result<Opened, Failure>> {
        self.open(place, new).boxed()
    }

    fn act<'a>(&'a self, place: &'a Place, allowed: Allowed) -> BoxFuture<'a, Result<(), Failure>> {
        self.act(place, allowed).boxed()
    }

    fn offered<'a>(
        &'a self,
        place: &'a Place,
        number: u64,
        _: &'a [(String, String)],
    ) -> BoxFuture<'a, Result<Offered, Failure>> {
        self.offered(place, number).boxed()
    }

    /// GitLab names the project itself.
    fn timeline<'a>(
        &'a self,
        place: &'a Place,
        _: &'a Repository,
        number: u64,
    ) -> BoxFuture<'a, Result<Timeline, NoTimeline>> {
        self.timeline(place, number).boxed()
    }

    fn check<'a>(
        &'a self,
        place: &'a Place,
        asked: &'a AskedCheck,
    ) -> BoxFuture<'a, Result<CheckDetails, Failure>> {
        self.check(place, asked).boxed()
    }

    fn tickets<'a>(
        &'a self,
        place: &'a Place,
        kind: Kind,
        asked: &'a str,
        most: Option<i64>,
    ) -> BoxFuture<'a, Result<Vec<Ticket>, Failure>> {
        self.tickets(place, kind, asked, most).boxed()
    }

    fn watching(&self) -> Option<&dyn Watching> {
        Some(self)
    }

    fn search_rules(&self) -> SearchRules {
        SearchRules {
            number_first: true,
            ..Default::default()
        }
    }
}

fn sign_in_on(host: &str) -> [&str; 4] {
    ["auth", "status", "--hostname", host]
}

fn is_about_the_sign_in(text: &str) -> bool {
    says_any(
        text,
        &[
            "401",
            "unauthorized",
            "not logged in",
            "authentication failed",
            "no token",
            "invalid token",
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_words_are_about_the_sign_in() {
        for text in ["HTTP 401", "401: Unauthorized", "Not logged in to a.b"] {
            assert!(is_about_the_sign_in(text), "{text}");
        }
        for text in ["id 1401", "401px", "no tokens"] {
            assert!(!is_about_the_sign_in(text), "{text}");
        }
    }
}
