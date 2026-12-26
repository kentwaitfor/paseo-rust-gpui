//! Answers to requests about the skills that Paseo installs for agent programs.

use paseo_core::skills::{Kind, Selection, State, Step, tidy_names};
use paseo_protocol::{
    AgentSkillOperation, AgentSkillOperationAdd, AgentSkillOperationDelete,
    AgentSkillOperationUpdate, AgentSkillSelection, AgentSkillSelectionAll,
    AgentSkillSelectionCustom, AgentSkillsConfirmation, AgentSkillsGetStatusResponse,
    AgentSkillsGetStatusResponsePayload, AgentSkillsGetStatusResponsePayloadState as Shown,
    AgentSkillsImportLegacySelectionRequest, AgentSkillsImportLegacySelectionResponse,
    AgentSkillsImportLegacySelectionResponsePayload, AgentSkillsReconcileResponse,
    AgentSkillsReconcileResponsePayload, AgentSkillsSaveSelectionRequest,
    AgentSkillsSaveSelectionResponse, AgentSkillsSaveSelectionResponsePayload,
    AgentSkillsUninstallResponse, AgentSkillsUninstallResponsePayload,
    SessionOutboundMessage as Answer,
};

use super::Daemon;
use crate::skills::{NotDone, Saved, Snapshot};
use crate::updates::Update;

/// The three answers that only differ in their names.
macro_rules! snapshot_answer {
    ($snapshot:expr, $request_id:expr, $answer:ident, $payload:ident) => {{
        let Snapshot { status, selection } = $snapshot;
        Answer::$answer(Box::new($answer {
            r#type: Default::default(),
            payload: $payload {
                state: shown(status.state),
                ops: status.steps.into_iter().map(operation).collect(),
                available: status.available,
                installed: status.installed,
                selection: to_protocol(selection),
                request_id: $request_id,
            },
        }))
    }};
}

pub async fn status(daemon: &Daemon, request_id: String) -> Result<Answer, NotDone> {
    let snapshot = daemon.skills.status(&daemon.settings).await?;
    Ok(snapshot_answer!(
        snapshot,
        request_id,
        AgentSkillsGetStatusResponse,
        AgentSkillsGetStatusResponsePayload
    ))
}

pub async fn reconcile(daemon: &Daemon, request_id: String) -> Result<Answer, NotDone> {
    let snapshot = daemon.skills.repair(&daemon.settings).await?;
    Ok(snapshot_answer!(
        snapshot,
        request_id,
        AgentSkillsReconcileResponse,
        AgentSkillsReconcileResponsePayload
    ))
}

pub async fn uninstall(daemon: &Daemon, request_id: String) -> Result<Answer, NotDone> {
    let snapshot = daemon.skills.uninstall(&daemon.settings).await?;
    Ok(snapshot_answer!(
        snapshot,
        request_id,
        AgentSkillsUninstallResponse,
        AgentSkillsUninstallResponsePayload
    ))
}

pub async fn save(
    daemon: &Daemon,
    request: AgentSkillsSaveSelectionRequest,
) -> Result<Answer, NotDone> {
    let confirmed = request.confirmed_removals.unwrap_or_default();
    let confirmed = tidy_names(confirmed.iter().map(String::as_str));
    let next = from_protocol(request.selection);
    let saved = daemon
        .skills
        .save(&daemon.settings, next, confirmed)
        .await?;
    let (Snapshot { status, selection }, confirmation_required) = match saved {
        Saved::Done { snapshot, is_new } => {
            if is_new {
                daemon.updates.publish(Update::Settings);
            }
            (snapshot, None)
        }
        Saved::Unconfirmed { snapshot, removals } => {
            (snapshot, Some(AgentSkillsConfirmation { removals }))
        }
    };
    Ok(Answer::AgentSkillsSaveSelectionResponse(Box::new(
        AgentSkillsSaveSelectionResponse {
            r#type: Default::default(),
            payload: AgentSkillsSaveSelectionResponsePayload {
                state: shown(status.state),
                ops: status.steps.into_iter().map(operation).collect(),
                available: status.available,
                installed: status.installed,
                selection: to_protocol(selection),
                confirmation_required,
                request_id: request.request_id,
            },
        },
    )))
}

pub async fn import(
    daemon: &Daemon,
    request: AgentSkillsImportLegacySelectionRequest,
) -> Result<Answer, NotDone> {
    let selection = from_protocol(request.selection);
    let (imported, selection) = daemon.skills.import(&daemon.settings, selection).await?;
    if imported {
        daemon.updates.publish(Update::Settings);
    }
    Ok(Answer::AgentSkillsImportLegacySelectionResponse(Box::new(
        AgentSkillsImportLegacySelectionResponse {
            r#type: Default::default(),
            payload: AgentSkillsImportLegacySelectionResponsePayload {
                request_id: request.request_id,
                imported,
                selection: to_protocol(selection),
            },
        },
    )))
}

fn shown(state: State) -> Shown {
    match state {
        State::NotInstalled => Shown::NotInstalled,
        State::UpToDate => Shown::UpToDate,
        State::Drift => Shown::Drift,
    }
}

fn operation(step: Step) -> AgentSkillOperation {
    let name = step.name;
    match step.kind {
        Kind::Add => {
            let kind = Default::default();
            AgentSkillOperation::Add(Box::new(AgentSkillOperationAdd { kind, name }))
        }
        Kind::Update => {
            let kind = Default::default();
            AgentSkillOperation::Update(Box::new(AgentSkillOperationUpdate { kind, name }))
        }
        Kind::Delete => {
            let kind = Default::default();
            AgentSkillOperation::Delete(Box::new(AgentSkillOperationDelete { kind, name }))
        }
    }
}

fn from_protocol(selection: AgentSkillSelection) -> Selection {
    match selection {
        AgentSkillSelection::All(_) => Selection::All,
        AgentSkillSelection::Custom(chosen) => Selection::Custom {
            skills: tidy_names(chosen.skills.iter().map(String::as_str)),
        },
    }
}

fn to_protocol(selection: Selection) -> AgentSkillSelection {
    match selection {
        Selection::All => {
            let mode = Default::default();
            AgentSkillSelection::All(Box::new(AgentSkillSelectionAll { mode }))
        }
        Selection::Custom { skills } => {
            let mode = Default::default();
            AgentSkillSelection::Custom(Box::new(AgentSkillSelectionCustom { mode, skills }))
        }
    }
}
