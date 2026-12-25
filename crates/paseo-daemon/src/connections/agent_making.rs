//! Creates agents that other agents ask for.

use std::path::Path;

use paseo_core::agents::caller::{InMode, check_labels};
use paseo_core::agents::creating::Beginner;
use paseo_core::agents::following::Beginning;
use paseo_core::agents::news::about_waiting;
use paseo_core::agents::{Agent, Config, Plan, Visibility, title_from};
use paseo_core::workspaces::Wishes;
use serde_json::{Map, json};
use uuid::Uuid;

use super::tool_requests::Tools;
use super::{describe_agent, naming};
use crate::adapters::uploads::Words;
use crate::agent_tools::creation::{self, Asked, Place};
use crate::agent_tools::{Arguments, Outcome};
use crate::catalogs::Offered;
use crate::followers::Follow;
use crate::workspaces::OpenError;

const FOLLOWED: &str = "You have a durable subscription to this agent and will be notified when it settles (idle with no active work or PR watches), errors, needs input, or closes while active.";
const LEAVING: &str = "Call unsubscribe_agent to stop receiving updates.";
const NOT_FOLLOWED: &str = "Creation acknowledged. You are not subscribed to this agent; call subscribe_agent if you want lifecycle updates, or check with get_agent_status/get_agent_activity.";
const FOR_THE_USER: &str = "Creation acknowledged. Observe completion using get_agent_status/get_agent_activity or SDK/RPC subscriptions and wait APIs.";

/// Where a new agent works.
struct Seat {
    workspace: String,
    cwd: String,
}

impl Tools {
    pub(super) async fn create(&self, arguments: Arguments) -> Outcome {
        let asked = creation::read(arguments, self.caller.is_some())?;
        let caller = match &self.caller {
            Some(id) => {
                let caller = self.daemon.agents.get(id).await;
                Some(caller.map_err(|_| format!("Parent agent {id} not found"))?)
            }
            None => None,
        };
        let caller = caller.as_ref();
        let seat = self.seat(&asked, caller).await?;
        if caller.is_some() {
            check_labels(&asked.labels).map_err(|error| error.to_string())?;
        }
        let follow = asked.follow.unwrap_or(!asked.detached);
        let follower = caller.filter(|_| follow).map(|caller| caller.id.clone());
        let (detached, prompt) = (asked.detached, asked.prompt.clone());
        let plan = self.plan(asked, caller, seat).await?;

        let id = plan.id.clone();
        let agents = &self.daemon.agents;
        agents
            .create(plan)
            .await
            .map_err(|error| error.to_string())?;
        if let Some(follower) = &follower {
            let follow = Follow {
                follower: follower.clone(),
                followed: id.clone(),
                by_birth: Some(!detached),
                last: None,
                beginning: Beginning {
                    active: true,
                    first: true,
                },
            };
            let following = self.daemon.followers.follow(follow).await;
            let following = following.ok_or("Agent subscriptions are not configured")?;
            following.map_err(|error| error.to_string())?;
        }
        if let Err(error) = self.begin(&id, prompt, caller).await {
            if let Some(follower) = follower {
                self.daemon.followers.unfollow(follower, id).await;
            }
            return Err(error);
        }
        let agent = agents.get(&id).await.map_err(|error| error.to_string())?;
        let guidance = match (caller, &follower) {
            (None, _) => FOR_THE_USER.into(),
            (Some(_), None) => NOT_FOLLOWED.into(),
            (Some(caller), Some(_)) => {
                let steers = agents.can_steer(&caller.id).await;
                format!("{FOLLOWED} {} {LEAVING}", about_waiting(steers))
            }
        };
        let modes = agent.session.modes.iter();
        Ok(json!({
            "agentId": agent.id,
            "type": agent.provider,
            "status": describe_agent::agent(&agent).status,
            "cwd": agent.cwd,
            "workspaceId": agent.workspace_id,
            "currentModeId": agent.session.mode,
            "availableModes": modes.map(describe_agent::mode).collect::<Vec<_>>(),
            "detached": detached,
            "subscribed": follower.is_some(),
            "guidance": guidance,
        }))
    }

    /// Finds the workspace of the new agent, or makes one.
    async fn seat(&self, asked: &Asked, caller: Option<&Agent>) -> Result<Seat, String> {
        let own = |caller: &Agent, cwd| {
            let workspace = caller.workspace_id.clone();
            let id = &caller.id;
            let workspace =
                workspace.ok_or_else(|| format!("Caller agent {id} has no current workspace"));
            Ok(Seat {
                workspace: workspace?,
                cwd,
            })
        };
        let folder = |asked: Option<&str>| self.folder(asked, caller);
        match (&asked.place, caller) {
            (Place::Usual, Some(caller)) => own(caller, caller.cwd.clone()),
            (Place::Current { folder: asked }, Some(caller)) => {
                own(caller, folder(asked.as_deref())?)
            }
            (Place::Current { .. }, None) => {
                Err("workspace current requires an agent-scoped tool session".into())
            }
            (
                Place::Existing {
                    workspace,
                    folder: asked,
                },
                _,
            ) => {
                let entry = self.daemon.workspaces.find(workspace).await;
                let entry = entry.filter(|entry| entry.workspace.archived_at.is_none());
                let Some(entry) = entry else {
                    return Err(format!("Workspace {workspace} not found"));
                };
                let asked = asked.as_deref().filter(|asked| !asked.is_empty());
                Ok(Seat {
                    workspace: workspace.clone(),
                    cwd: match asked {
                        Some(asked) => folder(Some(asked))?,
                        None => entry.workspace.cwd,
                    },
                })
            }
            (Place::New { folder: path }, _) => {
                self.new_seat(folder(path.as_deref())?, asked, caller).await
            }
            // The daemon's own folder.
            (Place::Usual, None) => self.new_seat(folder(Some("."))?, asked, None).await,
        }
    }

    fn folder(&self, asked: Option<&str>, caller: Option<&Agent>) -> Result<String, String> {
        let asked = asked.map(str::trim).filter(|asked| !asked.is_empty());
        let base = caller.map_or(".", |caller| &*caller.cwd);
        match (asked, caller) {
            (Some(asked), _) => Ok(self.daemon.workspaces.within(Path::new(base), asked)),
            (None, Some(caller)) => Ok(caller.cwd.clone()),
            (None, None) => Err("cwd is required".into()),
        }
    }

    async fn new_seat(
        &self,
        cwd: String,
        asked: &Asked,
        caller: Option<&Agent>,
    ) -> Result<Seat, String> {
        let wishes = Wishes {
            title: title_from(&asked.prompt),
            background: caller.is_some_and(is_hidden).then_some(true),
            parent: caller.and_then(|caller| caller.workspace_id.clone()),
            ..Wishes::default()
        };
        let made = self.daemon.workspaces.create(&cwd, wishes).await;
        let workspace = made
            .map_err(|error| match error {
                OpenError::NotFound(path) => {
                    format!("Working directory does not exist: {path}")
                }
                other => other.to_string(),
            })?
            .workspace;
        let first = Words::from(&*asked.prompt);
        naming::after(&self.daemon, None, &first, None)(&workspace);
        Ok(Seat {
            workspace: workspace.workspace_id,
            cwd: workspace.cwd,
        })
    }

    async fn plan(&self, asked: Asked, caller: Option<&Agent>, seat: Seat) -> Result<Plan, String> {
        let id = &asked.provider;
        let catalogs = self.daemon.agents.catalogs();
        let entry = catalogs.one(&Some(seat.cwd.clone()), id).await;
        let entry = entry.ok_or_else(|| format!("Provider {id} is not configured"))?;
        let catalog = match entry.offered {
            _ if entry.about.disabled => return Err(format!("Provider '{id}' is disabled")),
            Offered::Ready { catalog, .. } => catalog,
            Offered::Broken(error) => return Err(error),
            Offered::Missing | Offered::Loading => {
                return Err(format!("Provider '{id}' is not available"));
            }
        };
        let settings = asked.settings;
        // The same provider goes on with the caller's options.
        let options = caller.filter(|caller| caller.provider == *id);
        let options = options.and_then(|caller| caller.config.provider_options.clone());
        let mut options = options.unwrap_or_default();
        options.extend(settings.features.unwrap_or_default());
        let of_caller = caller.and_then(|caller| catalogs.provider(&caller.provider));
        let provider = catalogs.provider(id);
        let known = match caller {
            Some(caller) => self.daemon.agents.modes_of(caller).await,
            None => vec![],
        };
        let beginner = Beginner {
            provider: id,
            mode: settings.mode_id.as_deref(),
            modes: &catalog.modes,
            silencer: provider.as_ref().and_then(|provider| provider.silencer()),
            caller: caller.map(|caller| InMode {
                provider: &caller.provider,
                mode: caller.session.mode.as_deref(),
                modes: &known,
                asks_nobody: (of_caller.as_ref())
                    .is_some_and(|provider| provider.asks_nobody(&caller.options)),
            }),
        };
        let mode = beginner.begin(&mut options);
        let mode = mode.map_err(|error| error.to_string())?;
        let instructions = settings.system_prompt.unwrap_or_default().trim().to_owned();
        let hidden = asked.background;
        let hidden = hidden.unwrap_or_else(|| caller.is_some_and(is_hidden));
        let mut plan = Plan {
            id: Uuid::new_v4().to_string(),
            provider: asked.provider,
            cwd: seat.cwd,
            workspace_id: Some(seat.workspace),
            title: Some(asked.title),
            labels: asked.labels,
            metadata: Map::new(),
            config: Config {
                model: Some(asked.model),
                mode,
                thinking: settings.thinking_option_id,
                provider_options: Some(options).filter(|options| !options.is_empty()),
                instructions: Some(instructions).filter(|text| !text.is_empty()),
                ..Config::default()
            },
            visibility: match hidden {
                true => Visibility::Background,
                false => Visibility::default(),
            },
        };
        match caller {
            _ if asked.detached => plan.work_for_nobody(),
            Some(caller) => plan.work_for_one_on(&self.daemon.identity.server_id, &caller.id),
            None => {}
        }
        Ok(plan)
    }

    /// Gives the new agent its first message.
    async fn begin(&self, id: &str, prompt: String, caller: Option<&Agent>) -> Result<(), String> {
        let agents = &self.daemon.agents;
        let content = agents.read_words(Words::from(&*prompt)).await;
        let content = content.map_err(|error| error.to_string())?;
        let message = Uuid::new_v4().to_string();
        let sender = match caller {
            Some(caller) => Some(agents.sender(&caller.id).await),
            None => None,
        };
        let begun = agents.begin(id, content, sender, &message).await;
        let told = agents.announce(id).await;
        begun.and(told).map(drop).map_err(|error| error.to_string())
    }
}

fn is_hidden(agent: &Agent) -> bool {
    agent.visibility == Visibility::Background
}
