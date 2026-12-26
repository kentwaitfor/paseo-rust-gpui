//! Schedules in the form of the protocol, which is also that of their files.

use indexmap::IndexMap;
use paseo_core::schedules::{
    Cadence, Draft, Expiry, Isolation, Moment, NewAgent, NewAgentUpdate, Run, RunStatus, Schedule,
    ScheduleError, ScheduleId, Status, Target, Update,
};
use paseo_protocol::{
    ScheduleCadence, ScheduleCadenceCron, ScheduleCadenceEvery, ScheduleCreateRequest,
    ScheduleCreateRequestTarget as Asked, ScheduleRun, ScheduleRunStatus, ScheduleStatus,
    ScheduleSummary, ScheduleTarget, ScheduleTargetAgent, ScheduleTargetNewAgent,
    ScheduleTargetNewAgentConfig, ScheduleTargetNewAgentConfigIsolation, ScheduleUpdateRequest,
    ScheduleUpdateRequestNewAgentConfigIsolation, StoredSchedule,
};
use serde_json::{Map, Value};

use super::clock::{read, written};

/// Why a file is not that of a schedule.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unusable {
    #[error(transparent)]
    Id(#[from] ScheduleError),
    #[error("\"{0}\" is not a time")]
    Time(String),
    #[error("it has no prompt")]
    Prompt,
}

fn time(text: &str) -> Result<Moment, Unusable> {
    read(text).ok_or_else(|| Unusable::Time(text.into()))
}

fn some_time(text: Option<&String>) -> Result<Option<Moment>, Unusable> {
    text.map(|text| time(text)).transpose()
}

fn expiry(text: String) -> Expiry {
    Expiry {
        at: read(&text),
        text,
    }
}

fn cadence(cadence: ScheduleCadence) -> Cadence {
    match cadence {
        ScheduleCadence::Every(every) => Cadence::Every(every.every_ms),
        ScheduleCadence::Cron(cron) => Cadence::Cron {
            expression: cron.expression.trim().into(),
            zone: cron.timezone.map(|zone| zone.trim().to_owned()),
        },
    }
}

fn shown_cadence(cadence: &Cadence) -> ScheduleCadence {
    match cadence {
        Cadence::Every(every_ms) => ScheduleCadence::Every(Box::new(ScheduleCadenceEvery {
            r#type: Default::default(),
            every_ms: *every_ms,
        })),
        Cadence::Cron { expression, zone } => {
            ScheduleCadence::Cron(Box::new(ScheduleCadenceCron {
                r#type: Default::default(),
                expression: expression.clone(),
                timezone: zone.clone(),
            }))
        }
    }
}

fn new_agent(config: ScheduleTargetNewAgentConfig) -> Target {
    let trimmed = |text: Option<String>| text.map(|text| text.trim().to_owned());
    let fields = |fields: Option<IndexMap<String, Value>>| {
        fields.map(|fields| fields.into_iter().collect::<Map<_, _>>())
    };
    Target::NewAgent(Box::new(NewAgent {
        provider: config.provider,
        cwd: config.cwd.trim().into(),
        mode: trimmed(config.mode_id),
        model: trimmed(config.model),
        thinking: trimmed(config.thinking_option_id),
        archive_on_finish: config.archive_on_finish,
        isolation: config.isolation.map(|isolation| match isolation {
            ScheduleTargetNewAgentConfigIsolation::Local => Isolation::Local,
            ScheduleTargetNewAgentConfigIsolation::Worktree => Isolation::Worktree,
        }),
        title: config.title.map(trimmed),
        provider_options: fields(config.provider_options),
        feature_values: fields(config.feature_values),
        system_prompt: config.system_prompt,
        mcp_servers: fields(config.mcp_servers),
    }))
}

fn shown_target(target: &Target) -> ScheduleTarget {
    let config = match target {
        Target::Agent(agent) => {
            return ScheduleTarget::Agent(Box::new(ScheduleTargetAgent {
                r#type: Default::default(),
                agent_id: agent.clone(),
            }));
        }
        Target::NewAgent(config) => config,
    };
    let fields = |fields: &Option<Map<String, Value>>| {
        let fields = fields.clone();
        fields.map(|fields| fields.into_iter().collect::<IndexMap<_, _>>())
    };
    ScheduleTarget::NewAgent(Box::new(ScheduleTargetNewAgent {
        r#type: Default::default(),
        config: ScheduleTargetNewAgentConfig {
            provider: config.provider.clone(),
            cwd: config.cwd.clone(),
            mode_id: config.mode.clone(),
            model: config.model.clone(),
            thinking_option_id: config.thinking.clone(),
            archive_on_finish: config.archive_on_finish,
            isolation: config.isolation.map(|isolation| match isolation {
                Isolation::Local => ScheduleTargetNewAgentConfigIsolation::Local,
                Isolation::Worktree => ScheduleTargetNewAgentConfigIsolation::Worktree,
            }),
            title: config.title.clone(),
            provider_options: fields(&config.provider_options),
            feature_values: fields(&config.feature_values),
            system_prompt: config.system_prompt.clone(),
            mcp_servers: fields(&config.mcp_servers),
        },
    }))
}

fn run(run: ScheduleRun) -> Result<Run, Unusable> {
    Ok(Run {
        scheduled_for: time(&run.scheduled_for)?,
        started_at: time(&run.started_at)?,
        ended_at: some_time(run.ended_at.as_ref())?,
        id: run.id,
        status: match run.status {
            ScheduleRunStatus::Running => RunStatus::Running,
            ScheduleRunStatus::Succeeded => RunStatus::Succeeded,
            ScheduleRunStatus::Failed => RunStatus::Failed,
        },
        agent: run.agent_id,
        workspace: run.workspace_id.flatten(),
        output: run.output,
        error: run.error,
    })
}

pub fn shown_run(run: &Run) -> ScheduleRun {
    ScheduleRun {
        id: run.id.clone(),
        scheduled_for: written(run.scheduled_for),
        started_at: written(run.started_at),
        ended_at: run.ended_at.map(written),
        status: match run.status {
            RunStatus::Running => ScheduleRunStatus::Running,
            RunStatus::Succeeded => ScheduleRunStatus::Succeeded,
            RunStatus::Failed => ScheduleRunStatus::Failed,
        },
        agent_id: run.agent.clone(),
        workspace_id: run.workspace.clone().map(Some),
        output: run.output.clone(),
        error: run.error.clone(),
    }
}

pub fn stored(schedule: StoredSchedule) -> Result<Schedule, Unusable> {
    if schedule.prompt.is_empty() {
        return Err(Unusable::Prompt);
    }
    Ok(Schedule {
        id: ScheduleId::parse(&schedule.id)?,
        name: schedule.name,
        prompt: schedule.prompt,
        cadence: cadence(schedule.cadence),
        target: match schedule.target {
            ScheduleTarget::Agent(target) => Target::Agent(target.agent_id),
            ScheduleTarget::NewAgent(target) => new_agent(target.config),
        },
        status: match schedule.status {
            ScheduleStatus::Active => Status::Active,
            ScheduleStatus::Paused => Status::Paused,
            ScheduleStatus::Completed => Status::Completed,
        },
        created_at: time(&schedule.created_at)?,
        updated_at: time(&schedule.updated_at)?,
        next_run_at: some_time(schedule.next_run_at.as_ref())?,
        last_run_at: some_time(schedule.last_run_at.as_ref())?,
        paused_at: some_time(schedule.paused_at.as_ref())?,
        expires_at: schedule.expires_at.map(expiry),
        max_runs: schedule.max_runs,
        runs: schedule
            .runs
            .into_iter()
            .map(run)
            .collect::<Result<_, _>>()?,
    })
}

pub fn shown(schedule: &Schedule) -> StoredSchedule {
    StoredSchedule {
        id: schedule.id.as_str().into(),
        name: schedule.name.clone(),
        prompt: schedule.prompt.clone(),
        cadence: shown_cadence(&schedule.cadence),
        target: shown_target(&schedule.target),
        status: match schedule.status {
            Status::Active => ScheduleStatus::Active,
            Status::Paused => ScheduleStatus::Paused,
            Status::Completed => ScheduleStatus::Completed,
        },
        created_at: written(schedule.created_at),
        updated_at: written(schedule.updated_at),
        next_run_at: schedule.next_run_at.map(written),
        last_run_at: schedule.last_run_at.map(written),
        paused_at: schedule.paused_at.map(written),
        expires_at: schedule
            .expires_at
            .as_ref()
            .map(|expiry| expiry.text.clone()),
        max_runs: schedule.max_runs,
        runs: schedule.runs.iter().map(shown_run).collect(),
    }
}

/// The same without its runs.
pub fn summary(schedule: &Schedule) -> ScheduleSummary {
    let all = shown(schedule);
    ScheduleSummary {
        id: all.id,
        name: all.name,
        prompt: all.prompt,
        cadence: all.cadence,
        target: all.target,
        status: all.status,
        created_at: all.created_at,
        updated_at: all.updated_at,
        next_run_at: all.next_run_at,
        last_run_at: all.last_run_at,
        paused_at: all.paused_at,
        expires_at: all.expires_at,
        max_runs: all.max_runs,
    }
}

/// The schedule that a client asks for.
pub fn draft(request: ScheduleCreateRequest) -> Draft {
    Draft {
        name: request.name,
        prompt: request.prompt,
        cadence: cadence(request.cadence),
        target: match request.target {
            Asked::Self_(target) => Target::Agent(target.agent_id),
            Asked::Agent(target) => Target::Agent(target.agent_id),
            Asked::NewAgent(target) => new_agent(target.config),
        },
        max_runs: request.max_runs,
        expires_at: request.expires_at.map(expiry),
        run_on_create: request.run_on_create,
    }
}

/// The new values that a client sends for a schedule.
pub fn update(request: ScheduleUpdateRequest) -> Update {
    Update {
        name: request.name,
        prompt: request.prompt,
        cadence: request.cadence.map(cadence),
        new_agent: request.new_agent_config.map(|config| NewAgentUpdate {
            provider: config.provider,
            cwd: config.cwd,
            model: config.model,
            mode: config.mode_id,
            thinking: config.thinking_option_id,
            archive_on_finish: config.archive_on_finish,
            isolation: config.isolation.map(|isolation| match isolation {
                ScheduleUpdateRequestNewAgentConfigIsolation::Local => Isolation::Local,
                ScheduleUpdateRequestNewAgentConfigIsolation::Worktree => Isolation::Worktree,
            }),
        }),
        max_runs: request.max_runs,
        expires_at: request.expires_at.map(|text| text.map(expiry)),
    }
}
