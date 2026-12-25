//! Finds repositories that the user could clone.

use serde::Deserialize;

use super::{Failure, GitHub, USUAL};

/// A repository on GitHub, as the user can choose it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosted {
    pub id: String,
    pub name: String,
    pub full_name: String,
    pub description: Option<String>,
    pub is_private: bool,
    pub updated_at: String,
    /// In the way that the user chose for `gh`.
    pub address: String,
}

impl GitHub {
    /// The user's own repositories if `query` is empty. `folder` only is where `gh` runs.
    pub async fn repositories(
        &self,
        folder: &str,
        query: &str,
        most: Option<i64>,
    ) -> Result<Vec<Hosted>, Failure> {
        let run = |args: &[&str]| self.program.call(args).within(folder).run();
        let most = most.unwrap_or(USUAL);
        let limit = most.to_string();
        let query = query.trim();
        if query.is_empty() {
            let fields = "id,name,nameWithOwner,description,isPrivate,updatedAt,sshUrl,url";
            let list = ["repo", "list", "--json", fields, "--limit", &limit];
            let (listed, uses_ssh) = tokio::try_join!(run(&list), self.uses_ssh(folder))?;
            return self.hosted(&listed, uses_ssh);
        }
        let fields = "id,name,fullName,description,isPrivate,updatedAt,url";
        let start = [
            "search", "repos", query, "--json", fields, "--limit", &limit,
        ];
        let general = [&start[..], &["--sort", "updated", "--order", "desc"]].concat();
        let private = [&start[..], &["--visibility=private"]].concat();
        // The general search can be full before it comes to a private repository.
        let private = async {
            match names_visibility(query) {
                true => Ok(String::new()),
                false => run(&private).await,
            }
        };
        let (general, private, uses_ssh) =
            tokio::try_join!(run(&general), private, self.uses_ssh(folder))?;
        let (general, private) = (
            self.hosted(&general, uses_ssh)?,
            self.hosted(&private, uses_ssh)?,
        );
        Ok(ranked(general, private, usize::try_from(most).unwrap_or(0)))
    }

    fn hosted(&self, printed: &str, uses_ssh: bool) -> Result<Vec<Hosted>, Failure> {
        let found: Vec<Found> = self.program.read(printed, "[]")?;
        found.into_iter().map(|one| one.hosted(uses_ssh)).collect()
    }

    /// Whether the user prefers SSH to the web.
    async fn uses_ssh(&self, folder: &str) -> Result<bool, Failure> {
        let ask = ["config", "get", "git_protocol", "--host", "github.com"];
        match self.program.call(&ask).within(folder).run().await {
            Ok(protocol) => Ok(protocol.eq_ignore_ascii_case("ssh")),
            Err(Failure::Refused { .. }) => Ok(false),
            Err(failure) => Err(failure),
        }
    }
}

/// Whether the user already says whose eyes a repository is for.
fn names_visibility(query: &str) -> bool {
    query.split_whitespace().any(|word| {
        let word = word.to_ascii_lowercase();
        let word = word.strip_prefix('-').unwrap_or(&word);
        matches!(word, "is:public" | "is:private" | "is:internal")
    })
}

/// Private ones come first.
fn ranked(general: Vec<Hosted>, private: Vec<Hosted>, most: usize) -> Vec<Hosted> {
    let also_private = general.iter().filter(|one| one.is_private).cloned();
    let mut all: Vec<Hosted> = private.into_iter().chain(also_private).collect();
    all.extend(general);
    let mut found: Vec<Hosted> = vec![];
    for one in all {
        match found.iter_mut().find(|other| other.id == one.id) {
            Some(same) => *same = one,
            None => found.push(one),
        }
    }
    found.truncate(most);
    found
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    id: Id,
    name: String,
    /// The lists and the search have different names for it.
    #[serde(alias = "nameWithOwner")]
    full_name: String,
    description: Option<String>,
    is_private: bool,
    updated_at: String,
    /// Only in lists.
    ssh_url: Option<String>,
    url: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Id {
    Text(String),
    Number(serde_json::Number),
}

impl Found {
    fn hosted(self, uses_ssh: bool) -> Result<Hosted, Failure> {
        let full_name = self.full_name.trim().to_owned();
        if !full_name.contains('/') {
            let missing = format!("GitHub repository is missing owner identity: {full_name}");
            return Err(Failure::Useless(missing));
        }
        let ssh = || format!("git@github.com:{}.git", self.full_name);
        let address = match uses_ssh {
            true => self.ssh_url.unwrap_or_else(ssh),
            false => self.url,
        };
        Ok(Hosted {
            id: match self.id {
                Id::Text(id) => id.trim().to_owned(),
                Id::Number(id) => id.to_string(),
            },
            name: self.name.trim().to_owned(),
            full_name,
            description: self.description,
            is_private: self.is_private,
            updated_at: self.updated_at,
            address: address.trim().to_owned(),
        })
    }
}
