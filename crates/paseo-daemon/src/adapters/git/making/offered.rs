//! Worktrees with the branch of a pull request.

use paseo_core::git::{Offered, OfferedAt, Source, branch_name, free_name};
use sha2::{Digest, Sha256};

use super::super::command::{Call, Failure, run};
use super::super::{git, read_refs};
use super::{NotMade, Plan, SHORT_LIMIT, check, current, forget, tip};

/// The remotes that the branch of a pull request has to do with.
pub(super) struct Links {
    /// Commits go there.
    push: Option<Target>,
    /// The remote in this repository that has the branch, too.
    follows: Option<String>,
    head: String,
}

/// A remote for one branch only.
struct Target {
    name: String,
    address: String,
    is_fork: bool,
    /// Of a fork, until the user says that they trust it.
    untrusted: Option<Source>,
}

/// Gets the branch of a pull request under a name that is free here.
pub(super) async fn plan(repository: &str, offered: &Offered) -> Result<Plan, NotMade> {
    let wanted = offered.local_name();
    check(repository, &wanted).await?;
    let branch = free_name(&wanted, &read_refs(repository).await?.locals());
    let from = fetch(repository, offered, &format!("refs/heads/{branch}")).await?;
    let fetched = tip(repository, &branch).await;
    let planned = finish_plan(repository, offered, &branch, &from).await;
    match (planned, fetched) {
        (Ok(plan), fetched) => Ok(Plan { fetched, ..plan }),
        (Err(error), Some(commit)) => {
            forget(repository, &branch, &commit).await;
            Err(error)
        }
        (Err(error), None) => Err(error),
    }
}

async fn finish_plan(
    repository: &str,
    offered: &Offered,
    branch: &str,
    from: &str,
) -> Result<Plan, NotMade> {
    let links = links(repository, offered, branch, from).await?;
    let base = base_name(repository, &offered.base).await?;
    let known = on_remote(repository, from, &base).await;
    Ok(Plan {
        branch: branch.to_owned(),
        base: known
            .clone()
            .unwrap_or_else(|| branch_name(&base).to_owned()),
        args: vec![branch.to_owned()],
        fetched: None,
        offer: Some((offered.clone(), known, links)),
        untrusted: offered.untrusted.clone(),
    })
}

/// Gets a pull request without making a branch of it. Returns where a new branch on top of it starts, and what that is
/// compared with.
pub(super) async fn aside(
    repository: &str,
    offered: &Offered,
) -> Result<(String, String), NotMade> {
    let start = offered.aside();
    // Paseo wants a main branch also if the pull request turns out to be compared with its own.
    let base = base_name(repository, &offered.base).await?;
    let from = fetch(repository, offered, &start).await?;
    let next = Some(offered.next_base()).filter(|name| !name.is_empty());
    let next = next.unwrap_or(&base);
    let base = on_remote(repository, &from, next).await;
    Ok((start, base.unwrap_or_else(|| next.to_owned())))
}

/// The name of the branch that gets the commits.
async fn base_name(repository: &str, named: &str) -> Result<String, NotMade> {
    let named = named.trim();
    if !named.is_empty() {
        return Ok(named.to_owned());
    }
    let current = current(repository).await;
    let base = read_refs(repository).await?.base(current.as_deref());
    Ok(base.ok_or(NotMade::NoBase)?.branch)
}

/// Gets the commits from the first remote that has them. Returns its name.
async fn fetch(repository: &str, offered: &Offered, to: &str) -> Result<String, NotMade> {
    let mut last = String::new();
    for OfferedAt { remote, reference } in &offered.at {
        let what = format!("+{reference}:{to}");
        let fetch = Call::new(repository, &["fetch", remote, &what, "--force"]).changes();
        match fetch.run().await {
            Ok(_) => return Ok(remote.clone()),
            Err(Failure::Refused { code, said, .. }) if code == "1" || code == "128" => {
                last = format!("\n{said}\n");
            }
            Err(error) => return Err(error.into()),
        }
    }
    let tried = offered.at.iter();
    let tried: Vec<String> = tried
        .map(|place| format!("{} {}", place.remote, place.reference))
        .collect();
    Err(NotMade::NotFetched {
        to: to.to_owned(),
        tried: tried.join(", "),
        said: last,
    })
}

/// The full name of a branch on a remote, with its newest commits if there is a connection.
async fn on_remote(repository: &str, remote: &str, branch: &str) -> Option<String> {
    let is_other = branch == "HEAD" || branch.ends_with("/HEAD");
    if is_other || branch.contains("..") || branch.contains("@{") {
        return None;
    }
    let name = format!("refs/remotes/{remote}/{branch}");
    let what = format!("+refs/heads/{branch}:{name}");
    let fetch = Call::new(repository, &["fetch", remote, &what]);
    let _ = fetch.alone(SHORT_LIMIT).run().await;
    let show = ["show-ref", "--verify", "--quiet", &name];
    git(repository, &show).await.map(|_| name)
}

async fn links(
    repository: &str,
    offered: &Offered,
    branch: &str,
    from: &str,
) -> Result<Links, NotMade> {
    let head = &offered.head;
    let mut follows = None;
    let address = match &offered.fork {
        Some(fork) => fork.address.clone(),
        None if !offered.has_branch => None,
        None => {
            if track(repository, from, head).await? {
                follows = Some(from.to_owned());
            }
            // Git sends a branch with another name only if it hears where to.
            let ask = ["remote", "get-url", "--push", from];
            let address = match branch != head {
                true => git(repository, &ask).await,
                false => None,
            };
            address.map(|address| address.trim().to_owned())
        }
    };
    let address = address.filter(|address| !address.is_empty());
    let push = address.map(|address| Target {
        name: name_for(offered, &address),
        address,
        is_fork: offered.fork.is_some(),
        untrusted: offered.untrusted.clone().filter(|_| offered.fork.is_some()),
    });
    Ok(Links {
        push,
        follows,
        head: head.clone(),
    })
}

/// The name of the remote for a pull request. All worktrees of a repository share its remotes, and pull requests of
/// different repositories can have the same number.
fn name_for(offered: &Offered, address: &str) -> String {
    let what = serde_json::json!([address, offered.head, offered.fork.is_some()]);
    let digest = Sha256::digest(what.to_string());
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("paseo-pr-{}-{digest}", offered.number)
}

/// Gets a branch of a remote, and makes sure that later ones get it too. `false` if it is not there.
async fn track(repository: &str, remote: &str, head: &str) -> Result<bool, NotMade> {
    let what = format!("refs/heads/{head}:refs/remotes/{remote}/{head}");
    let forced = format!("+{what}");
    let fetch = Call::new(repository, &["fetch", remote, &forced]).changes();
    match fetch.run().await {
        Ok(_) => {}
        Err(Failure::Refused { code, .. }) if code == "1" || code == "128" => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    let key = format!("remote.{remote}.fetch");
    let ask = Call::new(repository, &["config", "--get-all", &key]).also_fine(1);
    let known = ask.run().await?.text();
    let all = format!("refs/heads/*:refs/remotes/{remote}/*");
    let is_known = known.lines().any(|line| {
        let line = line.trim();
        let line = line.strip_prefix('+').unwrap_or(line);
        line == what || line == all
    });
    if !is_known {
        change(repository, &["config", "--add", &key, &forced]).await?;
    }
    Ok(true)
}

/// Tells Git where the commits of `branch` come from, and where they go.
pub(super) async fn link(repository: &str, branch: &str, links: &Links) -> Result<(), NotMade> {
    let head = &links.head;
    if let Some(Target {
        name,
        address,
        is_fork,
        untrusted,
    }) = &links.push
    {
        let of_remote = |setting: &str| format!("remote.{name}.{setting}");
        change(repository, &["config", &of_remote("url"), address]).await?;
        let push = format!("HEAD:refs/heads/{head}");
        change(repository, &["config", &of_remote("push"), &push]).await?;
        let key = format!("branch.{branch}.pushRemote");
        change(repository, &["config", &key, name]).await?;
        if let Some(source) = untrusted {
            super::distrust(repository, &super::remote_key(name), source).await?;
        }
        if *is_fork {
            let fetch = format!("+refs/heads/{head}:refs/remotes/{name}/{head}");
            change(repository, &["config", &of_remote("fetch"), &fetch]).await?;
            if track(repository, name, head).await? {
                follow(repository, branch, name, head).await?;
            }
        }
    }
    match &links.follows {
        Some(remote) => follow(repository, branch, remote, head).await,
        None => Ok(()),
    }
}

async fn follow(repository: &str, branch: &str, remote: &str, head: &str) -> Result<(), NotMade> {
    let there = format!("{remote}/{head}");
    change(repository, &["branch", "--set-upstream-to", &there, branch]).await
}

async fn change(repository: &str, args: &[&str]) -> Result<(), NotMade> {
    Call::new(repository, args).changes().run().await?;
    Ok(())
}

/// The remotes of a repository, in their order, with their addresses. None if Git cannot say.
pub async fn remotes(folder: &str) -> Vec<(String, String)> {
    let ask = ["config", "-z", "--get-regexp", r"^remote\..+\.url$"];
    let printed = run(folder, &ask).await;
    let printed = printed.map(|printed| printed.text()).unwrap_or_default();
    let entries = printed.split('\0').filter_map(|entry| {
        let (key, address) = entry.split_once('\n')?;
        let name = key.strip_prefix("remote.")?.strip_suffix(".url")?;
        Some((name.to_owned(), address.trim().to_owned()))
    });
    entries.collect()
}
