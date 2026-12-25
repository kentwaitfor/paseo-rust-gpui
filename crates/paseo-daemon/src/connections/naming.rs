//! Names a new workspace and its branch after its first message, with a small model. The workspace has the
//! start of the message as its title until then.

use std::sync::Arc;

use paseo_core::agents::{Config, Helper, Hint, helpers, title_from, written};
use paseo_core::asking::ask_again;
use paseo_core::workspaces::naming::{self, Beginning, Names, Style};
use paseo_core::workspaces::{Checkout, Workspace};

use super::Daemon;
use crate::adapters::git;
use crate::adapters::uploads::Words;
use crate::agents::{Question, now};

/// The small and fast models that Paseo asks, the best first.
const USUAL: [Hint; 4] = [
    ("haiku", None),
    ("gpt-5.4-mini", Some("low")),
    ("minimax-m3", None),
    ("nemotron-3-super", None),
];

/// Looks for names once there is a workspace.
pub struct Namer {
    daemon: Arc<Daemon>,
    looks_at: Option<String>,
    beginning: Beginning,
    agent: Option<Helper>,
}

/// `looks_at` is the agent on the user's screen. `agent` is the one that the first message is for,
/// with its settings.
pub fn after(
    daemon: &Arc<Daemon>,
    looks_at: Option<String>,
    first: &Words,
    agent: Option<(&str, &Config)>,
) -> Namer {
    Namer {
        daemon: Arc::clone(daemon),
        looks_at,
        beginning: Beginning {
            text: first.text.clone(),
            pictures: first.pictures.len(),
            attached: first.attached.iter().map(written).collect(),
        },
        agent: agent.map(|(provider, config)| Helper {
            provider: provider.into(),
            model: config.model.clone(),
            thinking: config.thinking.clone(),
        }),
    }
}

impl Namer {
    /// Finds a title for a workspace.
    pub fn name(self, workspace: &Workspace) {
        let (id, cwd) = (workspace.workspace_id.clone(), workspace.cwd.clone());
        tokio::spawn(async move {
            let seen = self.helper(&cwd).await;
            if let Some(names) = self.find(&cwd, seen).await {
                self.save(&id, names.title, None).await;
            }
        });
    }

    /// Finds a title for a workspace with a new worktree, and a name for its branch if nobody chose one.
    pub fn name_with_branch(self, workspace: &Workspace) {
        // Nothing may happen by itself in there.
        if workspace.untrusted_source().is_some() {
            return;
        }
        let (id, cwd) = (workspace.workspace_id.clone(), workspace.cwd.clone());
        let root = workspace.worktree_root.clone();
        let root = root.unwrap_or_else(|| cwd.clone());
        tokio::spawn(async move {
            if naming::question(&self.beginning, &Style::default()).is_none() {
                return;
            }
            let seen = self.helper(&cwd).await;
            let (names, branch) = match self.name_branch(&root, &cwd, seen.clone()).await {
                Ok(found) => found,
                Err(error) => {
                    tracing::warn!(error, workspace = id, "the branch got no better name");
                    return;
                }
            };
            // Paseo asks again if there was no useful answer.
            let names = match names {
                Some(names) => Some(names),
                None => self.find(&cwd, seen).await,
            };
            let Some(names) = names else { return };
            let is_new = branch.is_some();
            self.save(&id, names.title, branch).await;
            if is_new {
                self.daemon.workspaces.read_again(&root).await;
            }
        });
    }

    /// The names that were found if the branch needed one, and what the branch is called now if that changed.
    async fn name_branch(
        &self,
        root: &str,
        cwd: &str,
        seen: Option<Helper>,
    ) -> Result<(Option<Names>, Option<String>), String> {
        let unnamed = git::Unnamed::take(root, &now()).await;
        let Some(unnamed) = unnamed.map_err(|error| error.to_string())? else {
            return Ok((None, None));
        };
        let Some(names) = self.find(cwd, seen).await else {
            return Ok((None, None));
        };
        let named = unnamed.name(&names.branch).await;
        Ok((Some(names), named.map_err(|error| error.to_string())?))
    }

    async fn helper(&self, cwd: &str) -> Option<Helper> {
        let seen = looks_at_one_in(&self.daemon, self.looks_at.as_deref(), cwd).await;
        seen.or_else(|| self.agent.clone())
    }

    async fn find(&self, cwd: &str, current: Option<Helper>) -> Option<Names> {
        let daemon = &self.daemon;
        let mut style = style_of_project(daemon, cwd).await;
        style.everywhere = instructions(daemon);
        let text = naming::question(&self.beginning, &style)?;
        let helpers = helpers_in(daemon, cwd, current.as_ref()).await;
        let question = Question {
            title: "Branch name generator",
            text,
            read: &naming::read,
            again: &ask_again,
        };
        daemon.agents.ask(&helpers, cwd, question).await
    }

    async fn save(&self, id: &str, title: String, branch: Option<String>) {
        if title.is_empty() {
            return;
        }
        let (first, at) = (title_from(&self.beginning.text), now());
        let workspaces = &self.daemon.workspaces;
        let named = workspaces.name_better(id, title, branch, first.as_deref(), &at);
        if let Err(error) = named.await {
            tracing::warn!(%error, workspace = id, "the new title was not saved");
        }
    }
}

/// What the agent on the user's screen runs with, if it works in this folder.
pub async fn looks_at_one_in(daemon: &Daemon, agent: Option<&str>, cwd: &str) -> Option<Helper> {
    let agent = daemon.agents.get(agent?).await.ok()?;
    (agent.cwd == cwd).then_some(Helper {
        provider: agent.provider,
        model: agent.session.model.or(agent.config.model),
        thinking: agent.config.thinking,
    })
}

/// The user's instructions for everything that a small model writes.
pub fn instructions(daemon: &Daemon) -> Option<String> {
    let settings = daemon.settings.chosen().remove("metadataGeneration")?;
    settings["instructions"].as_str().map(str::to_owned)
}

/// Who is asked in this folder, the best first. `current` is what the user works with.
pub async fn helpers_in(daemon: &Daemon, cwd: &str, current: Option<&Helper>) -> Vec<Helper> {
    let settings = daemon.settings.chosen().remove("metadataGeneration");
    let settings = settings.unwrap_or_default();
    let chosen = settings["providers"].as_array().into_iter().flatten();
    let chosen = chosen.filter_map(|one| {
        let some = |name: &str| one[name].as_str().map(str::to_owned);
        Some(Helper {
            provider: some("provider")?,
            model: some("model"),
            thinking: some("thinkingOptionId"),
        })
    });
    let chosen: Vec<_> = chosen.collect();
    let offers = daemon.agents.offers(cwd).await;
    helpers(&offers, &chosen, &USUAL, current)
}

/// What the project's `paseo.json` says about names.
async fn style_of_project(daemon: &Daemon, cwd: &str) -> Style {
    let [title, branch] = own_instructions(daemon, cwd, ["title", "branchName"]).await;
    Style {
        title,
        branch,
        everywhere: None,
    }
}

/// What the project's `paseo.json` says about these texts.
pub async fn own_instructions<const N: usize>(
    daemon: &Daemon,
    cwd: &str,
    names: [&str; N],
) -> [Option<String>; N] {
    let Ok(Checkout::Git { root, .. }) =
        git::checkout(cwd, daemon.workspaces.all_worktrees()).await
    else {
        return names.map(|_| None);
    };
    let project = daemon.scripts.configs.shown(&root).await;
    names.map(|name| {
        let text = &project["metadataGeneration"][name]["instructions"];
        text.as_str().map(str::to_owned)
    })
}
