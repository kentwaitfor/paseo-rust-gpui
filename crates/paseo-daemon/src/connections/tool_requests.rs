//! What agents ask of the daemon with their tools.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use paseo_core::agents::caller::check_labels;
use paseo_core::agents::following::Beginning;
use paseo_core::agents::news::{QUEUED, about_waiting};
use paseo_core::agents::{Agent, Change};
use paseo_core::timeline::activity;
use paseo_protocol::AgentActiveTurnBehavior;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::{Daemon, agent_requests, describe_agent};
use crate::agent_tools::{Failure, Outcome, Rules, Toolbox};
use crate::agents::{AgentError, Snapshot, When, ambiguous};
use crate::followers::Follow;

/// The tools that work so far.
const READY: [&str; 46] = [
    "create_workspace",
    "list_workspaces",
    "inspect_workspace",
    "archive_workspace",
    "create_agent",
    "send_agent_prompt",
    "subscribe_agent",
    "unsubscribe_agent",
    "list_agent_subscriptions",
    "get_agent_status",
    "list_agents",
    "cancel_agent",
    "archive_agent",
    "kill_agent",
    "update_agent",
    "rename_workspace",
    "update_workspace",
    "list_workspace_scripts",
    "start_workspace_script",
    "stop_workspace_script",
    "list_terminals",
    "create_terminal",
    "kill_terminal",
    "capture_terminal",
    "send_terminal_keys",
    "create_schedule",
    "create_heartbeat",
    "delete_heartbeat",
    "list_schedules",
    "inspect_schedule",
    "pause_schedule",
    "resume_schedule",
    "delete_schedule",
    "update_schedule",
    "schedule_logs",
    "run_schedule_once",
    "subscribe_change_request",
    "unsubscribe_change_request",
    "get_agent_activity",
    "set_agent_mode",
    "list_providers",
    "list_models",
    "list_profiles",
    "inspect_provider",
    "list_pending_permissions",
    "respond_to_permission",
];

const NEWS: &str = "You are subscribed to this agent and will be notified when it settles, errors, needs input, or closes while active.";
const NO_NEWS: &str = "You are not subscribed to this agent and will not be notified automatically. Call subscribe_agent if you want lifecycle updates.";
const DISPATCHED: &str = "Dispatch acknowledged. Observe completion using get_agent_status/get_agent_activity or SDK/RPC subscriptions and wait APIs.";
const FOLLOWS_ACTIVE: &str = "Subscribed. This agent is currently active; you will be notified when it settles, errors, needs input, or closes. Call unsubscribe_agent to stop receiving updates.";
const FOLLOWS_IDLE: &str = "Subscribed. This agent is currently idle; you will be notified on future turns when it settles, errors, needs input, or closes while active. Call unsubscribe_agent to stop receiving updates.";

/// The user follows agents and pull requests in the app, and has no heartbeats.
const FOR_AGENTS: [&str; 7] = [
    "create_heartbeat",
    "delete_heartbeat",
    "subscribe_change_request",
    "unsubscribe_change_request",
    "subscribe_agent",
    "unsubscribe_agent",
    "list_agent_subscriptions",
];

/// Agents in a list when the caller does not say.
const LISTED: i64 = 20;
/// Labels that begin like this only say what a client has open.
const OPEN_TAB: &str = "paseo.open-agent-tab.";

/// Does what one caller asks for.
pub struct Tools {
    pub daemon: Arc<Daemon>,
    /// `None` is the user, who may do everything.
    pub caller: Option<String>,
    pub rules: Rules,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct One {
    agent_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Letter {
    agent_id: String,
    prompt: String,
    session_mode: Option<String>,
    active_turn_behavior: Option<AgentActiveTurnBehavior>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Look {
    agent_id: String,
    limit: Option<f64>,
}

#[derive(Deserialize)]
struct Request {
    /// The address of a pull request.
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewMode {
    agent_id: String,
    mode_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Respond {
    agent_id: String,
    request_id: String,
    response: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct NewForm {
    agent_id: String,
    name: Option<String>,
    labels: Option<Map<String, Value>>,
    #[serde(default)]
    settings: NewSettings,
}

/// `Some(None)` takes a value away.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct NewSettings {
    mode_id: Option<String>,
    #[serde(deserialize_with = "given")]
    model: Option<Option<String>>,
    #[serde(deserialize_with = "given")]
    thinking_option_id: Option<Option<String>>,
    features: Option<Map<String, Value>>,
}

/// Tells `null` apart from a field that is missing.
pub fn given<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(from).map(Some)
}

impl Toolbox for Tools {
    fn server(&self) -> &str {
        &self.daemon.identity.server_id
    }

    fn is_for_an_agent(&self) -> bool {
        self.caller.is_some()
    }

    fn has(&self, tool: &str) -> bool {
        let has = READY.contains(&tool) && self.rules.allow(tool);
        has && (self.caller.is_some() || !FOR_AGENTS.contains(&tool))
    }

    fn call<'a>(
        &'a self,
        tool: &'a str,
        arguments: Map<String, Value>,
    ) -> BoxFuture<'a, Result<Value, Failure>> {
        Box::pin(async move {
            let outcome = match tool {
                "create_workspace" => return self.new_workspace(read(arguments)?).await,
                "list_workspaces" => self.workspaces(read(arguments)?).await,
                "inspect_workspace" => self.workspace(read(arguments)?).await,
                "archive_workspace" => return self.put_workspace_away(read(arguments)?).await,
                "rename_workspace" => self.rename_workspace(read(arguments)?).await,
                "update_workspace" => self.update_workspace(read(arguments)?).await,
                "create_agent" => self.create(arguments).await,
                "send_agent_prompt" => self.send(read(arguments)?).await,
                "subscribe_agent" => self.follow(read(arguments)?).await,
                "unsubscribe_agent" => self.unfollow(read(arguments)?).await,
                "list_agent_subscriptions" => self.followed().await,
                "get_agent_status" => self.status(read(arguments)?).await,
                "list_agents" => self.list(arguments).await,
                "cancel_agent" => {
                    let id = self.meant(&read::<One>(arguments)?.agent_id).await?;
                    let stopped = self.daemon.agents.stop(&id).await;
                    let stopped = stopped.map_err(|error| match error {
                        AgentError::NotFound(id) => format!("Agent {id} not found"),
                        error => plain(error),
                    })?;
                    Ok(json!({ "success": stopped }))
                }
                "archive_agent" => {
                    let id = self.meant(&read::<One>(arguments)?.agent_id).await?;
                    let by = self.caller.as_deref();
                    let agents = &self.daemon.agents;
                    agents.archive_by(&id, by).await.map_err(plain)?;
                    self.daemon.agents.announce(&id).await.map_err(plain)?;
                    done()
                }
                "kill_agent" => {
                    let id = self.meant(&read::<One>(arguments)?.agent_id).await?;
                    self.daemon.agents.put_down(&id).await;
                    done()
                }
                "update_agent" => self.update(read(arguments)?).await,
                "list_workspace_scripts" => self.scripts(read(arguments)?).await,
                "start_workspace_script" => self.start_script(read(arguments)?).await,
                "stop_workspace_script" => self.stop_script(read(arguments)?).await,
                "list_terminals" => self.terminals(read(arguments)?).await,
                "create_terminal" => self.open_terminal(read(arguments)?).await,
                "kill_terminal" => self.kill_terminal(read(arguments)?),
                "capture_terminal" => self.capture(read(arguments)?).await,
                "send_terminal_keys" => self.send_keys(read(arguments)?),
                "create_schedule" => self.make_schedule(read(arguments)?).await,
                "create_heartbeat" => self.make_heartbeat(read(arguments)?).await,
                "delete_heartbeat" => self.end_heartbeat(read(arguments)?).await,
                "list_schedules" => self.schedules().await,
                "inspect_schedule" => self.show_schedule(read(arguments)?).await,
                "pause_schedule" => self.pause_schedule(read(arguments)?).await,
                "resume_schedule" => self.resume_schedule(read(arguments)?).await,
                "delete_schedule" => self.delete_schedule(read(arguments)?).await,
                "update_schedule" => self.change_schedule(read(arguments)?).await,
                "schedule_logs" => self.schedule_runs(read(arguments)?).await,
                "run_schedule_once" => self.run_schedule(read(arguments)?).await,
                "subscribe_change_request" => self.watch(read(arguments)?).await,
                "unsubscribe_change_request" => self.unwatch(read(arguments)?).await,
                "get_agent_activity" => self.activity(read(arguments)?).await,
                "set_agent_mode" => self.set_mode(read(arguments)?).await,
                "list_providers" => self.providers().await,
                "list_models" => self.models(arguments).await,
                "list_profiles" => {
                    let mut chosen = self.daemon.settings.chosen();
                    let profiles = chosen.remove("agentProfiles");
                    Ok(json!({ "profiles": profiles.unwrap_or(json!([])) }))
                }
                "inspect_provider" => self.inspect(arguments).await,
                "list_pending_permissions" => Ok(self.permissions().await),
                "respond_to_permission" => self.respond(read(arguments)?).await,
                _ => Err(format!("This daemon does not have the tool {tool} yet")),
            };
            outcome.map_err(Failure::from)
        })
    }
}

impl Tools {
    /// The agent that uses the tool. `None` is the user.
    pub(super) async fn calling(&self) -> Result<Option<Agent>, String> {
        let Some(id) = &self.caller else {
            return Ok(None);
        };
        let caller = self.daemon.agents.get(id).await;
        let caller = caller.map_err(|_| format!("Parent agent {id} not found"))?;
        Ok(Some(caller))
    }

    async fn meant(&self, id: &str) -> Result<String, String> {
        self.daemon.agents.meant(id).await
    }

    async fn watch(&self, request: Request) -> Outcome {
        let caller = self.calling().await?;
        let caller = caller.ok_or("subscribe_change_request requires an agent-scoped session")?;
        let begun = self.daemon.watches.watch(&caller.id, &request.url).await?;
        serde_json::to_value(begun).map_err(|error| error.to_string())
    }

    async fn unwatch(&self, request: Request) -> Outcome {
        let caller = self.calling().await?;
        let caller = caller.ok_or("unsubscribe_change_request requires an agent-scoped session")?;
        let ended = self
            .daemon
            .watches
            .unwatch(&caller.id, &request.url)
            .await?;
        let (url, removed) = ended;
        Ok(json!({ "url": url, "removed": removed }))
    }

    async fn send(&self, letter: Letter) -> Outcome {
        let id = self.meant(&letter.agent_id).await?;
        let agents = &self.daemon.agents;
        let before = agents.get(&id).await;
        let waits = letter.active_turn_behavior == Some(AgentActiveTurnBehavior::Queue);
        let waits = waits || self.caller.is_some();
        let before = before.map_err(|_| match waits {
            true => format!("Agent {id} not found"),
            false => format!("Agent not found: {id}"),
        })?;
        let mode = letter.session_mode;
        if mode.is_some() {
            self.check_itself(&id, mode.as_deref(), None).await?;
        }
        let when = match letter.active_turn_behavior {
            Some(AgentActiveTurnBehavior::Queue) => When::Next,
            Some(AgentActiveTurnBehavior::Steer) => When::Now,
            Some(AgentActiveTurnBehavior::Interrupt) => When::Instead,
            None if self.caller.is_some() => When::Now,
            None => When::Instead,
        };
        let sender = match &self.caller {
            Some(caller) => Some(agents.sender(caller).await),
            None => None,
        };
        let message = waits.then(|| Uuid::new_v4().to_string());
        let text = letter.prompt;
        // Paseo has no id of its own for a message that also changes the mode.
        let message = message.as_deref().filter(|_| mode.is_none());
        let sent = agents
            .send_in_mode(&id, &*text, sender, message, when, mode)
            .await;
        let queued = sent.map_err(plain)?;
        let after = agents.get(&id).await.map_err(plain)?;
        let (subscribed, more) = match &self.caller {
            Some(caller) => self.about_news(caller, &id).await,
            None => (false, String::new()),
        };
        let mut answer = json!({
            "success": true,
            "status": describe_agent::agent(&after).status,
            "subscribed": subscribed,
        });
        let facts = match queued {
            Some(queued) => json!({
                "deliveryStatus": "queued",
                "messageId": queued.message_id,
                "activeTurnBehavior": agent_requests::behavior(queued.haste),
                "guidance": match &self.caller {
                    Some(_) => format!("{} {more}", queued.guidance),
                    None => QUEUED.into(),
                },
            }),
            None => {
                let turn = |agent: &Agent| {
                    let turn = agent.turn().map(|turn| turn.id.clone());
                    turn.or_else(|| agent.last_turn().map(str::to_owned))
                };
                let disposition = match turn(&before) == turn(&after) {
                    false => "turn_started",
                    true if when == When::Now => "steered",
                    true => "out_of_band",
                };
                json!({ "disposition": disposition, "guidance": DISPATCHED })
            }
        };
        if let (Some(answer), Value::Object(facts)) = (answer.as_object_mut(), facts) {
            answer.extend(facts);
        }
        Ok(answer)
    }

    /// Whether the caller will hear about the agent, and what it should do meanwhile.
    async fn about_news(&self, caller: &str, agent: &str) -> (bool, String) {
        let all = self.daemon.followers.all_of(caller.into()).await;
        if !all.iter().any(|following| following.followed == agent) {
            return (false, NO_NEWS.into());
        }
        let steers = self.daemon.agents.can_steer(caller).await;
        (true, format!("{NEWS} {}", about_waiting(steers)))
    }

    fn caller_of(&self, tool: &str) -> Result<&str, String> {
        let caller = self.caller.as_deref();
        caller.ok_or_else(|| format!("{tool} requires an agent-scoped session"))
    }

    async fn follow(&self, One { agent_id }: One) -> Outcome {
        let caller = self.caller_of("subscribe_agent")?;
        let id = self.meant(&agent_id).await?;
        if id == caller {
            return Err("An agent cannot subscribe to itself".into());
        }
        let agents = &self.daemon.agents;
        let agent = agents.get(&id).await;
        let agent = agent.map_err(|_| format!("Agent {agent_id} not found"))?;
        if agent.archived_at.is_some() {
            return Err(format!("Agent {id} is archived"));
        }
        let active = agents.has_work(&id).await.map_err(plain)?;
        // The caller only wants to hear about later turns.
        let last = agent.last_turn().unwrap_or("settled:initial").to_owned();
        let follow = Follow {
            follower: caller.into(),
            followed: id,
            by_birth: None,
            last: (!active).then_some(last),
            beginning: Beginning {
                active,
                first: false,
            },
        };
        let following = self.daemon.followers.follow(follow).await;
        let following = following.ok_or("Agent subscriptions are not configured")?;
        let following = following.map_err(|error| error.to_string())?;
        Ok(json!({
            "subscription": {
                "agentId": following.followed,
                "boundToParent": following.by_birth,
                "createdAt": following.since,
            },
            "targetStatus": describe_agent::agent(&agent).status,
            "targetWaitingOn": agent.waits_for(),
            "guidance": if active { FOLLOWS_ACTIVE } else { FOLLOWS_IDLE },
        }))
    }

    async fn unfollow(&self, One { agent_id }: One) -> Outcome {
        let caller = self.caller_of("unsubscribe_agent")?;
        let text = agent_id.trim();
        if text.is_empty() {
            return Err("Agent ID cannot be empty".into());
        }
        let followers = &self.daemon.followers;
        let all = followers.all_of(caller.into()).await.into_iter();
        let all: Vec<_> = all.map(|following| following.followed).collect();
        let lower = text.to_lowercase();
        let begins = |id: &&String| id.to_lowercase().starts_with(&lower);
        let mut found: Vec<_> = all.iter().filter(begins).cloned().collect();
        let id = if all.iter().any(|id| id == text) {
            text.to_owned()
        } else {
            match &*found {
                [] => self.meant(text).await?,
                [_] => found.remove(0),
                _ => return Err(ambiguous(text, &found)),
            }
        };
        let unsubscribed = followers.unfollow(caller.into(), id.clone()).await;
        Ok(json!({ "unsubscribed": unsubscribed, "agentId": id }))
    }

    async fn followed(&self) -> Outcome {
        let caller = self.caller_of("list_agent_subscriptions")?;
        let mut rows = vec![];
        for following in self.daemon.followers.all_of(caller.into()).await {
            let mut row = Map::new();
            let agent = self.daemon.agents.get(&following.followed).await;
            row.insert("agentId".into(), following.followed.into());
            if let Ok(agent) = agent {
                if let Some(title) = agent.title.clone().filter(|title| !title.is_empty()) {
                    row.insert("title".into(), title.into());
                }
                let status = json!(describe_agent::agent(&agent).status);
                row.insert("targetStatus".into(), status);
                row.insert("targetWaitingOn".into(), agent.waits_for().into());
            }
            row.insert("boundToParent".into(), following.by_birth.into());
            row.insert("createdAt".into(), following.since.into());
            rows.push(row);
        }
        Ok(json!({ "subscriptions": rows }))
    }

    async fn status(&self, One { agent_id }: One) -> Outcome {
        let id = self.meant(&agent_id).await?;
        let agent = self.daemon.agents.get(&id).await;
        let agent = agent.map_err(|_| format!("Agent {id} not found"))?;
        let agent = describe_agent::agent(&agent);
        Ok(json!({ "status": agent.status, "snapshot": agent }))
    }

    async fn list(&self, mut wanted: Map<String, Value>) -> Outcome {
        let background = wanted.remove("includeBackground");
        let limit = wanted.remove("limit").and_then(|limit| limit.as_i64());
        let request = json!({
            "type": "fetch_agents_request",
            "requestId": "",
            "order": "attention",
            "includeBackground": background.unwrap_or(false.into()),
            "filter": wanted,
            "page": { "limit": limit.unwrap_or(LISTED) },
        });
        let found = agent_requests::list_for_agent(&self.daemon, read(request)?).await;
        let found = found.map_err(|error| error.to_string())?;
        let agents: Vec<_> = found
            .entries
            .iter()
            .map(|entry| row(&entry.agent))
            .collect();
        Ok(json!({
            "agents": agents,
            "totalCount": found.page_info.total_count,
            "hasMore": found.page_info.has_more,
        }))
    }

    async fn activity(&self, Look { agent_id, limit }: Look) -> Outcome {
        let id = self.meant(&agent_id).await?;
        // Only whole entries count, and none is the same as no limit.
        let limit = limit.unwrap_or_default().max(0.0) as usize;
        let look = self.daemon.agents.look(&id, |agent, history| {
            let mode = agent.session.mode.clone();
            Ok((activity(history, limit)?, history.len(), mode))
        });
        let (content, count, mode) = look.await.map_err(plain)?;
        Ok(json!({
            "agentId": id, "updateCount": count, "content": content, "currentModeId": mode,
        }))
    }

    /// An agent may allow others everything, but not itself.
    async fn check_itself(
        &self,
        id: &str,
        mode: Option<&str>,
        options: Option<&Map<String, Value>>,
    ) -> Result<(), String> {
        if self.caller.as_deref() != Some(id) {
            return Ok(());
        }
        let agents = &self.daemon.agents;
        agents.check_own_change(id, mode, options).await
    }

    async fn change(&self, id: &str, change: Change) -> Result<(), String> {
        let agents = &self.daemon.agents;
        if agents.get(id).await.map_err(plain)?.archived_at.is_some() {
            return Err(format!("Agent is archived: {id}"));
        }
        agents.change(id, change, None).await.map_err(plain)?;
        Ok(())
    }

    async fn set_mode(&self, NewMode { agent_id, mode_id }: NewMode) -> Outcome {
        let id = self.meant(&agent_id).await?;
        self.check_itself(&id, Some(&mode_id), None).await?;
        self.change(&id, Change::Mode(mode_id.clone())).await?;
        Ok(json!({ "success": true, "newMode": mode_id }))
    }

    async fn update(&self, new: NewForm) -> Outcome {
        let id = self.meant(&new.agent_id).await?;
        let labels = new.labels.unwrap_or_default();
        if self.caller.is_some() {
            check_labels(&labels).map_err(|error| error.to_string())?;
        }
        let settings = new.settings;
        self.check_itself(&id, settings.mode_id.as_deref(), settings.features.as_ref())
            .await?;
        let changes = [
            settings.mode_id.map(Change::Mode),
            settings.model.map(Change::Model),
            settings.thinking_option_id.map(Change::Thinking),
            settings.features.map(Change::Options),
        ];
        for change in changes.into_iter().flatten() {
            self.change(&id, change).await?;
        }
        let name = new.name.map(|name| name.trim().to_owned());
        let name = name.filter(|name| !name.is_empty());
        if name.is_some() || !labels.is_empty() {
            let described = self.daemon.agents.describe(&id, name.as_deref(), &labels);
            described.await.map_err(plain)?;
        }
        done()
    }

    /// What the agents below the caller ask.
    async fn permissions(&self) -> Value {
        let agents = &self.daemon.agents;
        let below = match &self.caller {
            Some(caller) => Some(agents.below(caller).await),
            None => None,
        };
        let mut asking = agents.also_internal().await;
        asking.retain(|agent| {
            let seen = below.as_ref().is_none_or(|below| below.contains(&agent.id));
            seen && !agent.requests().is_empty()
        });
        asking.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
        let requests = |agent: &Snapshot| {
            let agent = describe_agent::agent(agent);
            let (id, status) = (agent.id, agent.status);
            let requests = agent.pending_permissions.into_iter();
            let row = move |request| json!({ "agentId": id, "status": status, "request": request });
            requests.map(row).collect::<Vec<_>>()
        };
        json!({ "permissions": asking.iter().flat_map(requests).collect::<Vec<_>>() })
    }

    async fn respond(&self, respond: Respond) -> Outcome {
        let id = self.meant(&respond.agent_id).await?;
        let agents = &self.daemon.agents;
        if let Some(caller) = &self.caller {
            let action = "respond to permissions for";
            let checked = agents.check_below(caller, &id, action).await;
            checked.map_err(|error| error.to_string())?;
        }
        let answer = read(respond.response)?;
        let answered = agents.answer(&id, &respond.request_id, &answer).await;
        answered.map_err(plain)?;
        done()
    }
}

/// An agent in a list, with what helps to choose one.
fn row(agent: &paseo_protocol::AgentSnapshotPayload) -> Value {
    let running = agent.runtime_info.as_ref();
    let running = running.and_then(|info| info.model.clone().flatten());
    let provider = match running.or(agent.model.clone()).filter(|it| !it.is_empty()) {
        Some(model) => format!("{}/{model}", agent.provider),
        None => agent.provider.clone(),
    };
    let labels = agent.labels.iter().flatten();
    let labels = labels.filter(|(name, _)| !name.starts_with(OPEN_TAB));
    let labels: Map<_, _> = labels
        .map(|(name, value)| (name.clone(), value.clone().into()))
        .collect();
    let mut row = json!({
        "agentId": agent.id,
        "title": agent.title.clone().unwrap_or_default(),
        "status": agent.status,
        "waitingOn": agent.waiting_on.filter(|count| *count > 0),
        "provider": provider,
        "workspaceId": agent.workspace_id,
        "cwd": agent.cwd,
        "updatedAt": agent.updated_at,
        "requiresAttention": agent.requires_attention.filter(|asks| *asks),
        "attentionReason": agent.attention_reason,
        "background": agent.background.filter(|background| *background),
        "archivedAt": agent.archived_at,
        "labels": Some(labels).filter(|labels| !labels.is_empty()),
    });
    if let Some(row) = row.as_object_mut() {
        row.retain(|_, value| !value.is_null());
    }
    row
}

pub fn done() -> Outcome {
    Ok(json!({ "success": true }))
}

fn plain(error: AgentError) -> String {
    error.to_string()
}

pub fn read<T: serde::de::DeserializeOwned>(arguments: impl Into<Value>) -> Result<T, String> {
    serde_json::from_value(arguments.into()).map_err(|error| error.to_string())
}
