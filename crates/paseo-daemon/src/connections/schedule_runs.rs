//! What the runs of schedules do with the agents and workspaces of this daemon.

use std::sync::{Arc, Weak};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use paseo_core::agents::creating::Beginner;
use paseo_core::agents::letters::Letter;
use paseo_core::agents::{Config, Outcome, Plan, Status, Variables, Visibility, title_from};
use paseo_core::git::Wanted;
use paseo_core::schedules::{Isolation, NewAgent};
use paseo_core::timeline::told;
use paseo_core::workspaces::Wishes;
use serde_json::Map;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::agent_requests::tool_servers;
use super::lanes::Ended;
use super::new_worktrees::{self, Goal, Wish};
use super::workspace_requests::{By, Put, Warn, put_away, summary};
use super::{Daemon, naming, setup_requests};
use crate::adapters::uploads::Words;
use crate::agents::{Agents, When, turn_failure};
use crate::schedules::{Newcomer, Place, Runner, Trouble};
use crate::updates::{News, Update, Updates};

/// Weak, because the task that looks for due schedules must not keep the daemon.
struct Runs(Weak<Daemon>);

/// Lets the schedules run.
pub fn begin(daemon: &Arc<Daemon>) {
    let schedules = Arc::clone(&daemon.schedules);
    let runs = Arc::new(Runs(Arc::downgrade(daemon)));
    tokio::spawn(async move { schedules.start(runs).await });
}

impl Runs {
    /// Does something with the daemon, unless that ends.
    fn with<T: Send + 'static, F>(
        &self,
        work: impl FnOnce(Arc<Daemon>) -> F,
    ) -> BoxFuture<'static, Result<T, String>>
    where
        F: Future<Output = Result<T, String>> + Send + 'static,
    {
        match self.0.upgrade() {
            Some(daemon) => work(daemon).boxed(),
            None => async { Err("The daemon ends".into()) }.boxed(),
        }
    }
}

impl Runner for Runs {
    fn tell(
        &self,
        agent: String,
        letter: Letter,
    ) -> BoxFuture<'static, Result<Option<String>, Trouble>> {
        let daemon = self.0.upgrade();
        async move {
            let ends = || Trouble::Failed("The daemon ends".into());
            tell(&daemon.ok_or_else(ends)?.agents, &agent, letter).await
        }
        .boxed()
    }

    fn place(&self, config: NewAgent, prompt: String) -> BoxFuture<'static, Result<Place, String>> {
        self.with(|daemon| async move { place(&daemon, config, prompt).await })
    }

    fn create(&self, new: Newcomer) -> BoxFuture<'static, Result<String, String>> {
        self.with(|daemon| async move { create(&daemon, new).await })
    }

    fn work(
        &self,
        agent: String,
        prompt: String,
    ) -> BoxFuture<'static, Result<Option<String>, String>> {
        self.with(|daemon| async move { work(&daemon, &agent, prompt).await })
    }

    fn put_away(&self, workspace: String) -> BoxFuture<'static, Result<(), String>> {
        self.with(|daemon| async move {
            match put_away(&daemon, &workspace, false, Warn::Except(None), By::Agent).await {
                Ended::Away(Put::Blocked(warnings)) => {
                    let why = summary(&warnings).unwrap_or_default();
                    tracing::warn!(why, workspace, "the workspace of a scheduled run stays");
                    Ok(())
                }
                Ended::Away(Put::Away { .. }) | Ended::Canceled(_) => Ok(()),
                Ended::Failed(error) => Err(error),
            }
        })
    }
}

async fn tell(agents: &Agents, id: &str, letter: Letter) -> Result<Option<String>, Trouble> {
    let agent = agents.get(id).await;
    let gone = |_| Trouble::Gone(format!("Agent {id} no longer exists"));
    let agent = agent.map_err(gone)?;
    if agent.archived_at.is_some() {
        return Err(Trouble::Gone(format!("Agent {id} is archived")));
    }
    if agent.works() {
        let error = format!("Agent {id} already has an active run");
        return Err(Trouble::Failed(error));
    }
    let Letter {
        id: message,
        sender,
        text,
    } = letter;
    let sent = agents.send_in_mode(id, &*text, sender, Some(&message), When::Now, None);
    let failed = |error: String| Trouble::Failed(error);
    sent.await.map_err(|error| failed(error.to_string()))?;
    rest(agents, id).await.map_err(failed)
}

/// Waits until the agent rests or asks the user. Returns its last words.
async fn rest(agents: &Agents, id: &str) -> Result<Option<String>, String> {
    let finish = agents.finish(id, None).await;
    let finish = finish.map_err(|error| error.to_string())?;
    if !finish.agent.requests().is_empty() {
        return Err(format!("Scheduled agent {id} is waiting for permission"));
    }
    if finish.agent.status() == Status::Error {
        let error = finish.last_message;
        return Err(error.unwrap_or_else(|| format!("Scheduled agent {id} failed")));
    }
    Ok(finish.last_message)
}

async fn place(daemon: &Arc<Daemon>, config: NewAgent, prompt: String) -> Result<Place, String> {
    let wishes = Wishes {
        title: title_from(&prompt),
        ..Wishes::default()
    };
    let namer = naming::after(daemon, None, &Words::from(&*prompt), None);
    let workspaces = &daemon.workspaces;
    let workspace = match config.isolation.unwrap_or(Isolation::Local) {
        Isolation::Local => {
            let made = workspaces.create_for_schedule(&config.cwd, wishes).await;
            let workspace = made.map_err(|error| error.to_string())?.workspace;
            namer.name(&workspace);
            workspace
        }
        Isolation::Worktree => {
            let wish = Wish {
                folder: Some(config.cwd),
                name: None,
                goal: Goal::Branch(Wanted::New {
                    name: None,
                    base: None,
                }),
            };
            // Only for a worktree, as in Paseo.
            let wishes = Wishes {
                expects_agent: true,
                ..wishes
            };
            let made = new_worktrees::make(workspaces, &daemon.code_hosts, wish, wishes);
            // On the heap, because it is too large for a stack in debug builds.
            let made = Box::pin(made).await;
            let workspace = made.map_err(|error| error.to_string())?.workspace;
            namer.name_with_branch(&workspace);
            setup_requests::begin(daemon, &workspace);
            workspace
        }
    };
    Ok(Place {
        workspace: workspace.workspace_id,
        cwd: workspace.cwd,
    })
}

async fn create(daemon: &Daemon, new: Newcomer) -> Result<String, String> {
    let agents = &daemon.agents;
    let plan = plan(agents, new).await?;
    let id = plan.id.clone();
    let created = agents.create(plan).await;
    created.map_err(|error| error.to_string())?;
    let told = agents.announce(&id).await;
    told.map(|_| id).map_err(|error| error.to_string())
}

async fn plan(agents: &Agents, new: Newcomer) -> Result<Plan, String> {
    let Newcomer {
        config,
        prompt,
        place,
        schedule,
        run,
    } = new;
    let catalog = agents.offer(&config.provider, &place.cwd).await;
    let catalog = catalog.map_err(|error| error.to_string())?;
    let mut mode = config.mode;
    let mut options = config.feature_values.unwrap_or_default();
    options.extend(config.provider_options.unwrap_or_default());
    let provider = agents.catalogs().provider(&config.provider);
    if let Some(provider) = &provider {
        provider.modernize(&mut mode, &mut options);
    }
    let beginner = Beginner {
        provider: &config.provider,
        mode: mode.as_deref(),
        modes: &catalog.modes,
        silencer: provider.as_ref().and_then(|provider| provider.silencer()),
        caller: None,
        unattended: true,
    };
    let mode = beginner.begin(&mut options);
    let mode = mode.map_err(|error| error.to_string())?;
    let title = config.title.flatten().map(|title| title.trim().to_owned());
    let title = title.filter(|title| !title.is_empty());
    let labels = [
        ("paseo.schedule-id", schedule.as_str()),
        ("paseo.schedule-run", &run),
    ];
    let labels = labels.map(|(name, value)| (name.to_owned(), value.into()));
    let servers = config.mcp_servers;
    Ok(Plan {
        id: Uuid::new_v4().to_string(),
        provider: config.provider,
        cwd: place.cwd,
        workspace_id: Some(place.workspace),
        title: title.or_else(|| title_from(&prompt)),
        passing_title: None,
        labels: Map::from_iter(labels),
        metadata: Map::new(),
        config: Config {
            model: config.model,
            mode,
            thinking: config.thinking,
            provider_options: Some(options).filter(|options| !options.is_empty()),
            instructions: config.system_prompt,
            tool_servers: tool_servers(servers.map(|servers| servers.into_iter().collect())),
            ..Config::default()
        },
        variables: Variables::default(),
        visibility: Visibility::default(),
    })
}

/// How the first turn of an agent ends.
struct FirstTurn(mpsc::UnboundedReceiver<Outcome>);

impl FirstTurn {
    fn of(agent: &str, updates: &Updates) -> Self {
        let (tell, heard) = mpsc::unbounded_channel();
        let agent = agent.to_owned();
        updates.listen(move |update| match &**update {
            Update::Stream(stream) if stream.agent == agent => match &stream.news {
                News::Ended { outcome, .. } => {
                    // Nobody may be there to hear it.
                    let _ = tell.send(outcome.clone());
                    false
                }
                _ => true,
            },
            Update::Left(departure) => departure.agent != agent,
            Update::Removed { agent: gone, .. } => *gone != agent,
            _ => true,
        });
        Self(heard)
    }

    async fn end(mut self) -> Outcome {
        // The agent can go without an end of its turn.
        self.0.recv().await.unwrap_or_else(|| Outcome::Canceled {
            reason: "closed".into(),
        })
    }
}

async fn work(daemon: &Daemon, id: &str, prompt: String) -> Result<Option<String>, String> {
    let agents = &daemon.agents;
    let content = agents.read_words(Words::from(&*prompt)).await;
    let content = content.map_err(|error| error.to_string())?;
    let turn = FirstTurn::of(id, &daemon.updates);
    let message = Uuid::new_v4().to_string();
    let begun = agents.begin(id, content, None, &message).await;
    begun.map_err(|error| error.to_string())?;
    let outcome = turn.end().await;
    if let Outcome::Failed {
        error,
        code,
        details,
    } = outcome
    {
        return Err(turn_failure(&error, code.as_deref(), details.as_deref()));
    }
    let rested = rest(agents, id).await;
    if matches!(outcome, Outcome::Canceled { .. }) {
        return Err(format!("Scheduled agent {id} was canceled"));
    }
    match rested?.filter(|text| !text.trim().is_empty()) {
        Some(text) => Ok(Some(text)),
        None => {
            let told = agents.look(id, |_, history| {
                let all = history.latest(history.len())?;
                Ok(told(all.iter().map(|entry| &entry.item)))
            });
            told.await.map(Some).map_err(|error| error.to_string())
        }
    }
}
