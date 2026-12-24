//! Names a new workspace after its first message, with a small model. The workspace has the start
//! of the message as its title until then.

use std::path::Path;
use std::sync::Arc;

use paseo_core::agents::{Config, Helper, Hint, helpers, title_from, written};
use paseo_core::workspaces::naming::{self, Beginning, Style};
use paseo_core::workspaces::{Checkout, Workspace};
use serde_json::Value;

use super::Daemon;
use super::outbox::Outbox;
use crate::adapters::uploads::Words;
use crate::adapters::{files, git};
use crate::agents::{Question, now};

/// The small and fast models that Paseo asks, the best first.
const USUAL: [Hint; 4] = [
    ("haiku", None),
    ("gpt-5.4-mini", Some("low")),
    ("minimax-m3", None),
    ("nemotron-3-super", None),
];

/// Starts to look for a name once there is a workspace.
pub type Namer = Box<dyn FnOnce(&Workspace) + Send + Sync>;

/// `agent` is the one that the first message is for, with its settings.
pub fn after(
    daemon: &Arc<Daemon>,
    outbox: &Outbox,
    first: &Words,
    agent: Option<(&str, &Config)>,
) -> Namer {
    let beginning = Beginning {
        text: first.text.clone(),
        pictures: first.pictures.len(),
        attached: first.attached.iter().map(written).collect(),
    };
    let agent = agent.map(|(provider, config)| Helper {
        provider: provider.into(),
        model: config.model.clone(),
        thinking: config.thinking.clone(),
    });
    let looks_at = outbox.presence().and_then(|presence| presence.agent);
    let daemon = Arc::clone(daemon);
    Box::new(move |workspace| {
        let (id, cwd) = (workspace.workspace_id.clone(), workspace.cwd.clone());
        tokio::spawn(async move {
            let seen = looks_at_one_in(&daemon, looks_at.as_deref(), &cwd).await;
            let Some(title) = find(&daemon, &cwd, &beginning, seen.or(agent)).await else {
                return;
            };
            let (first, at) = (title_from(&beginning.text), now());
            let workspaces = &daemon.workspaces;
            let named = workspaces.name_better(&id, title, first.as_deref(), &at);
            if let Err(error) = named.await {
                tracing::warn!(%error, workspace = id, "the new title was not saved");
            }
        });
    })
}

/// What the agent on the user's screen runs with, if it works in this folder.
async fn looks_at_one_in(daemon: &Daemon, agent: Option<&str>, cwd: &str) -> Option<Helper> {
    let agent = daemon.agents.get(agent?).await.ok()?;
    (agent.cwd == cwd).then_some(Helper {
        provider: agent.provider,
        model: agent.session.model.or(agent.config.model),
        thinking: agent.config.thinking,
    })
}

async fn find(
    daemon: &Daemon,
    cwd: &str,
    beginning: &Beginning,
    current: Option<Helper>,
) -> Option<String> {
    let settings = daemon.settings.chosen().remove("metadataGeneration");
    let settings = settings.unwrap_or_default();
    let mut style = style_of_project(cwd).await;
    style.everywhere = settings["instructions"].as_str().map(str::to_owned);
    let text = naming::question(beginning, &style)?;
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
    let helpers = helpers(&offers, &chosen, &USUAL, current.as_ref());
    let question = Question {
        text,
        read: &naming::read,
        again: &naming::ask_again,
    };
    let names = daemon.agents.ask(&helpers, cwd, question).await?;
    Some(names.title).filter(|title| !title.is_empty())
}

/// What the project's `paseo.json` says about names.
async fn style_of_project(cwd: &str) -> Style {
    let Checkout::Git { root, .. } = git::checkout(cwd).await else {
        return Style::default();
    };
    let path = Path::new(&root).join("paseo.json");
    let read = tokio::task::spawn_blocking(move || files::read_optional(&path)).await;
    let text = read.ok().and_then(Result::ok).flatten().unwrap_or_default();
    let project: Value = serde_json::from_str(&text).unwrap_or_default();
    let instructions = |name: &str| {
        let text = &project["metadataGeneration"][name]["instructions"];
        text.as_str().map(str::to_owned)
    };
    Style {
        title: instructions("title"),
        branch: instructions("branchName"),
        everywhere: None,
    }
}
