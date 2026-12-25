//! What a pull request says about its branch.

use paseo_core::git::{Fork, Offered, OfferedAt, Source};
use serde::Deserialize;

use super::{Failure, Gitea, Manner, Place, path_of};
use crate::adapters::host_program::not_null;

/// A pull request without a branch, which was only pushed for review.
const AGIT: u64 = 1;

/// An error of the host has no `head` and no `base`, and must not look like a branch that can be trusted.
#[derive(Deserialize)]
struct Found {
    #[serde(default, deserialize_with = "not_null")]
    flow: Option<u64>,
    head: Head,
    base: Base,
}

#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    r#ref: String,
    /// `None` if it was deleted.
    repo: Option<Holder>,
}

#[derive(Deserialize)]
struct Base {
    repo: Known,
}

#[derive(Deserialize)]
struct Known {
    id: u64,
}

#[derive(Deserialize)]
struct Holder {
    #[serde(default, deserialize_with = "not_null")]
    id: Option<u64>,
    ssh_url: Option<String>,
    html_url: Option<String>,
    owner: Option<Owner>,
}

#[derive(Deserialize)]
struct Owner {
    #[serde(default, deserialize_with = "not_null")]
    login: Option<String>,
}

impl Gitea {
    pub(super) async fn offered(&self, place: &Place, number: u64) -> Result<Offered, Failure> {
        let viewed = self.view(place, number).await?;
        let number = viewed.index;
        // `tea` leaves out where the branch is. It reads the repository from the folder, as it just did.
        let path = format!("{}/pulls/{number}", path_of(None));
        let found: Found = self.get(place, Manner::Plain, &path).await?;
        let pull = format!("refs/pull/{number}/head");
        let has_branch = found.flow != Some(AGIT) && found.head.r#ref != pull;
        let is_here =
            found.head.repo.as_ref().and_then(|there| there.id) == Some(found.base.repo.id);
        let is_trusted = is_here
            && has_branch
            && !found.head.r#ref.is_empty()
            && !found.head.r#ref.starts_with("refs/");
        let there = found.head.repo;
        let (owner, ssh, url) = match there {
            Some(there) => (
                there.owner.and_then(|owner| owner.login),
                there.ssh_url,
                there.html_url,
            ),
            None => (None, None, None),
        };
        let filled = |text: Option<String>| text.filter(|text| !text.is_empty());
        let owner = filled(owner.map(|owner| owner.trim().to_owned()));
        let untrusted = (!is_trusted).then(|| {
            let shown = Fork::shown(owner.as_deref(), url.as_deref().or(ssh.as_deref()));
            let source = Source::of_pull_request(place.kind.id(), number, &shown);
            source.ok_or_else(|| Failure::Useless("Pull request not found".into()))
        });
        let head = match viewed.head.split_once(':') {
            Some((_, branch)) => branch.to_owned(),
            None => viewed.head,
        };
        let at = |remote: &str, reference: String| OfferedAt {
            remote: remote.into(),
            reference,
        };
        // A branch of a fork has the name of another one at `origin`, and `upstream` can have another pull request
        // with this number.
        let branch = (is_here && has_branch && !head.is_empty())
            .then(|| at("origin", format!("refs/heads/{head}")));
        let places = [
            Some(at("origin", pull.clone())),
            branch,
            Some(at("upstream", pull)),
        ];
        Ok(Offered {
            number,
            head,
            base: viewed.base,
            at: places.into_iter().flatten().collect(),
            fork: (!is_here).then(|| Fork {
                address: filled(ssh).or(filled(url)),
                owner,
                keeps_name: false,
            }),
            has_branch,
            untrusted: untrusted.transpose()?,
        })
    }
}
