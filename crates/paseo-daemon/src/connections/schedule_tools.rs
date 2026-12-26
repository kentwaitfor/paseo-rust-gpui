//! Lets agents make schedules, and heartbeats for themselves.

use paseo_core::agents::Agent;
use paseo_core::schedules::words::{duration, every};
use paseo_core::schedules::{
    Cadence, Draft, Expiry, Isolation, NewAgent, NewAgentUpdate, Schedule, ScheduleError, Target,
    Update,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::tool_requests::{Tools, done, given};
use crate::agent_tools::Outcome;
use crate::agent_tools::creation::split;
use crate::schedules::Failure;
use crate::schedules::clock::{now, written};
use crate::schedules::form::{shown, shown_run, summary};

const UNCLEAR: &str = "provider must be <provider> or <provider>/<model>";

#[derive(Deserialize)]
pub struct One {
    id: String,
}

/// A new schedule or heartbeat. Only a schedule has the last fields.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct New {
    prompt: String,
    cron: String,
    timezone: Option<String>,
    name: Option<String>,
    max_runs: Option<i64>,
    expires_in: Option<String>,
    provider: Option<String>,
    cwd: Option<String>,
    isolation: Option<Place>,
    archive_on_finish: Option<bool>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Place {
    Local,
    Worktree,
}

/// `Some(None)` takes a value away.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Changed {
    id: String,
    cron: Option<String>,
    timezone: Option<String>,
    /// The older form, which the schema does not name.
    #[serde(default, deserialize_with = "anything")]
    every: Option<Value>,
    #[serde(default, deserialize_with = "given")]
    name: Option<Option<String>>,
    prompt: Option<String>,
    #[serde(default, deserialize_with = "anything")]
    max_runs: Option<Value>,
    provider: Option<String>,
    #[serde(default, deserialize_with = "given")]
    model: Option<Option<String>>,
    #[serde(default, deserialize_with = "given")]
    mode: Option<Option<String>>,
    cwd: Option<String>,
    archive_on_finish: Option<bool>,
    expires_in: Option<String>,
    clear_expires: Option<bool>,
}

/// Tells `null` apart from a field that is missing.
fn anything<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(from).map(Some)
}

/// A text without the spaces around it, if there is anything else.
fn filled(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

/// `codex` or `codex/gpt-5.4`.
fn provider_and_model(text: &str) -> Result<(String, Option<String>), String> {
    if !text.contains('/') {
        return Ok((text.into(), None));
    }
    let (provider, model) = split(text).ok_or(UNCLEAR)?;
    Ok((provider.into(), Some(model.into())))
}

/// When a schedule ends that lasts so long from now.
fn expiry(text: &str) -> Result<Expiry, String> {
    let at = duration(text).and_then(|millis| now().after(millis));
    let at = at.map_err(|error| error.to_string())?;
    Ok(Expiry {
        text: written(at),
        at: Some(at),
    })
}

fn told(shown: impl Serialize) -> Outcome {
    serde_json::to_value(shown).map_err(plain)
}

fn plain(error: impl ToString) -> String {
    error.to_string()
}

impl New {
    fn draft(self, target: Target) -> Result<Draft, String> {
        Ok(Draft {
            name: self.name,
            prompt: self.prompt,
            cadence: Cadence::Cron {
                expression: self.cron,
                zone: self.timezone,
            },
            target,
            max_runs: self.max_runs,
            expires_at: self.expires_in.as_deref().map(expiry).transpose()?,
            run_on_create: None,
        })
    }
}

impl Changed {
    fn cadence(&self) -> Result<Option<Cadence>, String> {
        let rhythm = match &self.every {
            None => None,
            Some(Value::String(text)) => filled(Some(text)),
            Some(Value::Null) => {
                return Err("Cannot read properties of null (reading 'trim')".into());
            }
            Some(_) => return Err("value.trim is not a function".into()),
        };
        let cron = filled(self.cron.as_deref());
        match (rhythm, cron) {
            (Some(_), Some(_)) => Err("Specify at most one of every or cron".into()),
            (_, None) if self.timezone.is_some() => {
                Err("timezone can only be used with cron".into())
            }
            (Some(rhythm), None) => every(rhythm).map(Some).map_err(|error| match error {
                ScheduleError::Duration(_) => {
                    let issue = json!({
                        "code": "custom", "message": error.to_string(), "path": [],
                    });
                    format!("{:#}", json!([issue]))
                }
                error => error.to_string(),
            }),
            (None, Some(cron)) => Ok(Some(Cadence::Cron {
                expression: cron.into(),
                zone: self.timezone.clone(),
            })),
            (None, None) => Ok(None),
        }
    }

    fn expiry(&self) -> Result<Option<Option<Expiry>>, String> {
        let clears = self.clear_expires == Some(true);
        match &self.expires_in {
            Some(_) if clears => Err("Specify at most one of expiresIn or clearExpires".into()),
            Some(text) => Ok(Some(Some(expiry(text)?))),
            None => Ok(clears.then_some(None)),
        }
    }

    /// The provider, and the model that either of the two fields names.
    fn provider(&self) -> Result<(Option<String>, Option<Option<String>>), String> {
        let model = self.model.clone();
        let Some(provider) = &self.provider else {
            return Ok((None, model));
        };
        let (provider, named) = provider_and_model(provider)?;
        let model = match (named, model) {
            (None, model) => model,
            (Some(_), Some(None)) => {
                return Err("provider specifies a model but model is null".into());
            }
            (Some(named), Some(Some(model))) if named != model => {
                return Err("Conflicting model values provided".into());
            }
            (named, _) => Some(named),
        };
        Ok((Some(provider), model))
    }

    /// `cwd` is the folder that the caller means.
    fn update(self, cwd: Option<String>) -> Result<Update, String> {
        let cadence = self.cadence()?;
        let expires_at = self.expiry()?;
        let (provider, model) = self.provider()?;
        let new_agent = NewAgentUpdate {
            provider,
            cwd,
            model,
            mode: self.mode,
            archive_on_finish: self.archive_on_finish,
            ..NewAgentUpdate::default()
        };
        Ok(Update {
            name: self.name,
            prompt: self.prompt,
            cadence,
            new_agent: (new_agent != NewAgentUpdate::default()).then_some(new_agent),
            max_runs: self.max_runs.map(|most| most.as_i64()),
            expires_at,
        })
    }
}

impl Tools {
    pub(super) async fn make_schedule(&self, new: New) -> Outcome {
        let caller = self.calling().await?;
        let config = self.new_agent(&new, caller.as_ref())?;
        let draft = new.draft(Target::NewAgent(Box::new(config)))?;
        let made = self.daemon.schedules.create_or_renew(draft).await;
        told(summary(&made.map_err(plain)?))
    }

    /// What the agents of a new schedule start with. They are like the caller, as far as nothing else is said.
    fn new_agent(&self, new: &New, caller: Option<&Agent>) -> Result<NewAgent, String> {
        let asked = filled(new.provider.as_deref());
        let named = asked.map(provider_and_model).transpose()?;
        let cwd = self.folder(Some(filled(new.cwd.as_deref()).unwrap_or(".")), caller)?;
        let common = NewAgent {
            cwd,
            isolation: new.isolation.map(|place| match place {
                Place::Local => Isolation::Local,
                Place::Worktree => Isolation::Worktree,
            }),
            archive_on_finish: new.archive_on_finish,
            ..NewAgent::default()
        };
        let Some(caller) = caller else {
            let (provider, model) = named.ok_or("provider is required when target is new-agent")?;
            return Ok(NewAgent {
                provider,
                model,
                ..common
            });
        };
        let some = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
        let config = &caller.config;
        let (provider, model) = match named {
            Some(named) => named,
            // An empty name is the caller's provider, but not its model.
            None if new.provider.is_some() => (caller.provider.clone(), None),
            None => (caller.provider.clone(), some(&config.model)),
        };
        let is_same = provider == caller.provider;
        let servers = config.tool_servers.as_ref().map(serde_json::to_value);
        let servers = servers.transpose().map_err(plain)?;
        Ok(NewAgent {
            provider,
            model,
            mode: some(&caller.session.mode).filter(|_| is_same),
            thinking: some(&config.thinking),
            provider_options: config.provider_options.clone().filter(|_| is_same),
            system_prompt: some(&config.instructions),
            mcp_servers: servers.and_then(|servers| servers.as_object().cloned()),
            ..common
        })
    }

    pub(super) async fn make_heartbeat(&self, new: New) -> Outcome {
        let caller = self.calling().await?;
        let caller = caller.ok_or("create_heartbeat requires an agent-scoped session")?;
        let draft = new.draft(Target::Agent(caller.id))?;
        let made = self.daemon.schedules.create_or_renew(draft).await;
        told(summary(&made.map_err(plain)?))
    }

    pub(super) async fn end_heartbeat(&self, One { id }: One) -> Outcome {
        let caller = self.caller.as_deref();
        let caller = caller.ok_or("Heartbeat operations require an agent-scoped session")?;
        let schedules = &self.daemon.schedules;
        let schedule = schedules.inspect(&id).await.map_err(plain)?;
        match schedule.agent() {
            None => Err(format!("Heartbeat not found: {id}")),
            Some(agent) if agent != caller => {
                Err(format!("Heartbeat {id} does not belong to caller {caller}"))
            }
            Some(_) => {
                schedules.delete(&id).await.map_err(plain)?;
                done()
            }
        }
    }

    pub(super) async fn schedules(&self) -> Outcome {
        let mut all = self.daemon.schedules.list().await;
        all.retain(|schedule| schedule.agent().is_none());
        Ok(json!({ "schedules": all.iter().map(summary).collect::<Vec<_>>() }))
    }

    /// A schedule that is not a heartbeat.
    async fn schedule(&self, id: &str) -> Result<Schedule, String> {
        let schedule = self.daemon.schedules.inspect(id).await.map_err(plain)?;
        match schedule.agent() {
            None => Ok(schedule),
            Some(_) => Err(plain(ScheduleError::NotFound(id.into()))),
        }
    }

    pub(super) async fn show_schedule(&self, One { id }: One) -> Outcome {
        told(shown(&self.schedule(&id).await?))
    }

    pub(super) async fn pause_schedule(&self, One { id }: One) -> Outcome {
        self.schedule(&id).await?;
        self.daemon.schedules.pause(&id).await.map_err(plain)?;
        done()
    }

    pub(super) async fn resume_schedule(&self, One { id }: One) -> Outcome {
        self.schedule(&id).await?;
        self.daemon.schedules.resume(&id).await.map_err(plain)?;
        done()
    }

    pub(super) async fn delete_schedule(&self, One { id }: One) -> Outcome {
        self.schedule(&id).await?;
        self.daemon.schedules.delete(&id).await.map_err(plain)?;
        done()
    }

    pub(super) async fn change_schedule(&self, changed: Changed) -> Outcome {
        self.schedule(&changed.id).await?;
        let cwd = match changed.cwd.as_deref() {
            Some(cwd) => Some(self.folder(Some(cwd), self.calling().await?.as_ref())?),
            None => None,
        };
        let id = changed.id.clone();
        let updated = self.daemon.schedules.update(&id, changed.update(cwd)?);
        told(shown(&updated.await.map_err(plain)?))
    }

    pub(super) async fn schedule_runs(&self, One { id }: One) -> Outcome {
        self.schedule(&id).await?;
        let runs = self.daemon.schedules.runs(&id).await.map_err(plain)?;
        Ok(json!({ "runs": runs.iter().map(shown_run).collect::<Vec<_>>() }))
    }

    pub(super) async fn run_schedule(&self, One { id }: One) -> Outcome {
        self.schedule(&id).await?;
        let ran: Result<_, Failure> = self.daemon.schedules.run_once(&id).await;
        told(shown(&ran.map_err(plain)?))
    }
}
