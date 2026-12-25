use std::path::Path;

use paseo_core::git;

use super::Unread;
use crate::adapters::git::{command::run, git, refs_of_checkout};

/// What the changes of a checkout are counted from: the branch, tag or commit that is `named`, or else its
/// base. `None` if there is none. `all` has the worktrees that Paseo made.
pub async fn base(folder: &str, named: Option<&str>, all: &Path) -> Result<Option<String>, Unread> {
    let refs = refs_of_checkout(folder, all).await?;
    Ok(Some(match refs.compared_from(named)? {
        None => return Ok(None),
        Some(git::From::Branch(name)) => name,
        Some(git::From::Commit(name)) => commit(folder, name).await?,
        Some(git::From::Missing(name)) => return Err(Unread::NoBase(name)),
    }))
}

/// The tag or the commit that has this name.
pub async fn commit(folder: &str, name: String) -> Result<String, Unread> {
    let is_hex = name.bytes().all(|byte| byte.is_ascii_hexdigit());
    if name.starts_with("refs/tags/") || (is_hex && name.len() >= 40) {
        let find = ["rev-parse", "--verify", &format!("{name}^{{commit}}")];
        run(folder, &find).await?;
        return Ok(name);
    }
    let name = name.trim();
    // Such a name stands for another commit tomorrow.
    let moves = name == "HEAD" || name.ends_with("/HEAD");
    if moves || name.contains("..") || name.contains("@{") {
        return Err(Unread::NoBaseBranch(name.to_owned()));
    }
    let tag = format!("refs/tags/{name}");
    if find(folder, &tag).await.is_some() {
        return Ok(tag);
    }
    let found = match is_hex && name.len() >= 4 {
        true => find(folder, name).await,
        false => None,
    };
    found.ok_or_else(|| Unread::NoBaseBranch(name.to_owned()))
}

async fn find(folder: &str, name: &str) -> Option<String> {
    let find = ["rev-parse", "--verify", "--quiet", "--end-of-options"];
    let find: Vec<&str> = find.into_iter().collect();
    let name = format!("{name}^{{commit}}");
    git(folder, &[find.as_slice(), &[&name]].concat()).await
}
