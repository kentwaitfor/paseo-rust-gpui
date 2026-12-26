//! Requests about updates of the providers' programs.

use paseo_core::program_updates::{Check, Operation, Outcome, Piece, ProgramUpdate, Voice};
use paseo_protocol::{
    ProviderInstallationCheckUpdatesRequestMessage,
    ProviderInstallationCheckUpdatesResponseMessage,
    ProviderInstallationCheckUpdatesResponseMessagePayload, ProviderInstallationUpdate,
    ProviderInstallationUpdateCheck, ProviderInstallationUpdateCheckAvailable,
    ProviderInstallationUpdateCheckCurrent, ProviderInstallationUpdateCheckError,
    ProviderInstallationUpdateCheckUnknown, ProviderInstallationUpdateClearedMessage,
    ProviderInstallationUpdateClearedMessagePayload, ProviderInstallationUpdateOperation,
    ProviderInstallationUpdateOperationFailed, ProviderInstallationUpdateOperationRunning,
    ProviderInstallationUpdateOperationSucceeded, ProviderInstallationUpdateOutput,
    ProviderInstallationUpdateOutputType, ProviderInstallationUpdateProgressMessage,
    ProviderInstallationUpdateProgressMessagePayload, ProviderInstallationUpdateRequestMessage,
    ProviderInstallationUpdateResponseMessage, ProviderInstallationUpdateResponseMessagePayload,
    ProviderInstallationUpdateSubscribeRequestMessage,
    ProviderInstallationUpdateSubscribeResponseMessage,
    ProviderInstallationUpdateSubscribeResponseMessagePayload, SessionOutboundMessage as Answer,
};
use uuid::Uuid;

use super::Daemon;
use super::outbox::Outbox;
use super::setup_requests::NeedsNewer;
use crate::program_updates::{Told, UpdateNews};

/// Whether there is a newer version. This asks online.
pub async fn check(
    daemon: &Daemon,
    request: ProviderInstallationCheckUpdatesRequestMessage,
) -> Answer {
    let again = request.refresh == Some(true);
    let catalogs = daemon.agents.catalogs();
    let checked = daemon
        .installations
        .check(catalogs, &request.provider, again);
    let (check, error) = match checked.await {
        Ok(check) => (check.map(checked_as), None),
        Err(error) => (None, Some(error)),
    };
    Answer::ProviderInstallationCheckUpdatesResponse(Box::new(
        ProviderInstallationCheckUpdatesResponseMessage {
            r#type: Default::default(),
            payload: ProviderInstallationCheckUpdatesResponseMessagePayload {
                provider: request.provider,
                update_check: check,
                error,
                request_id: request.request_id,
            },
        },
    ))
}

fn checked_as(check: Result<Check, String>) -> ProviderInstallationUpdateCheck {
    match check {
        Ok(Check::Current) => ProviderInstallationUpdateCheck::Current(Box::new(
            ProviderInstallationUpdateCheckCurrent {
                status: Default::default(),
            },
        )),
        Ok(Check::Available(version)) => ProviderInstallationUpdateCheck::Available(Box::new(
            ProviderInstallationUpdateCheckAvailable {
                status: Default::default(),
                versions: Some(vec![version]),
                message: None,
            },
        )),
        Ok(Check::Unknown(why)) => ProviderInstallationUpdateCheck::Unknown(Box::new(
            ProviderInstallationUpdateCheckUnknown {
                status: Default::default(),
                message: Some(why),
            },
        )),
        Err(message) => {
            ProviderInstallationUpdateCheck::Error(Box::new(ProviderInstallationUpdateCheckError {
                status: Default::default(),
                message,
            }))
        }
    }
}

/// The user wants the program to update itself.
pub fn update(daemon: &Daemon, request: ProviderInstallationUpdateRequestMessage) -> Answer {
    let catalogs = daemon.agents.catalogs();
    let started = daemon.installations.update(catalogs, &request.provider);
    let (update, error) = match started {
        Ok(update) => (Some(shown(update)), None),
        Err(error) => (None, Some(error)),
    };
    Answer::ProviderInstallationUpdateResponse(Box::new(
        ProviderInstallationUpdateResponseMessage {
            r#type: Default::default(),
            payload: ProviderInstallationUpdateResponseMessagePayload {
                provider: request.provider,
                update,
                error,
                request_id: request.request_id,
            },
        },
    ))
}

pub fn subscribe(
    daemon: &Daemon,
    request: ProviderInstallationUpdateSubscribeRequestMessage,
    outbox: &Outbox,
) -> Result<Answer, NeedsNewer> {
    if outbox.form.old.is_some() {
        return Err(NeedsNewer("Provider update"));
    }
    let (update, number) = daemon.installations.updates.of(&request.provider);
    let id = Uuid::new_v4().to_string();
    outbox.follow_program(id.clone(), request.provider.clone(), number);
    Ok(Answer::ProviderInstallationUpdateSubscribeResponse(
        Box::new(ProviderInstallationUpdateSubscribeResponseMessage {
            r#type: Default::default(),
            payload: ProviderInstallationUpdateSubscribeResponseMessagePayload {
                provider: request.provider,
                subscription_id: Some(id),
                update: update.map(shown),
                error: None,
                request_id: request.request_id,
            },
        }),
    ))
}

pub fn progress(news: &UpdateNews, subscription: String) -> Answer {
    let provider = news.provider.clone();
    match &news.what {
        Told::Came { operation, wrote } => Answer::ProviderInstallationUpdateProgress(Box::new(
            ProviderInstallationUpdateProgressMessage {
                r#type: Default::default(),
                payload: ProviderInstallationUpdateProgressMessagePayload {
                    subscription_id: Some(subscription),
                    provider,
                    operation: state(operation.clone()),
                    output: wrote.iter().cloned().map(output).collect(),
                },
            },
        )),
        Told::Cleared(id) => Answer::ProviderInstallationUpdateCleared(Box::new(
            ProviderInstallationUpdateClearedMessage {
                r#type: Default::default(),
                payload: ProviderInstallationUpdateClearedMessagePayload {
                    subscription_id: Some(subscription),
                    provider,
                    operation_id: id.clone(),
                },
            },
        )),
    }
}

fn shown(update: ProgramUpdate) -> ProviderInstallationUpdate {
    ProviderInstallationUpdate {
        operation: state(update.operation),
        output: update.output.into_iter().map(output).collect(),
        truncated: update.is_cut.then_some(true),
    }
}

fn output(piece: Piece) -> ProviderInstallationUpdateOutput {
    ProviderInstallationUpdateOutput {
        r#type: match piece.voice {
            Voice::Stdout => ProviderInstallationUpdateOutputType::Stdout,
            Voice::Stderr => ProviderInstallationUpdateOutputType::Stderr,
            Voice::Message => ProviderInstallationUpdateOutputType::Message,
        },
        text: piece.text,
    }
}

fn state(operation: Operation) -> ProviderInstallationUpdateOperation {
    let Operation {
        id,
        started_at,
        ended,
    } = operation;
    match ended {
        None => ProviderInstallationUpdateOperation::Running(Box::new(
            ProviderInstallationUpdateOperationRunning {
                status: Default::default(),
                id,
                started_at,
            },
        )),
        Some((finished_at, Outcome::Succeeded(message))) => {
            ProviderInstallationUpdateOperation::Succeeded(Box::new(
                ProviderInstallationUpdateOperationSucceeded {
                    status: Default::default(),
                    id,
                    started_at,
                    finished_at,
                    message: Some(message),
                },
            ))
        }
        Some((finished_at, Outcome::Failed(message))) => {
            ProviderInstallationUpdateOperation::Failed(Box::new(
                ProviderInstallationUpdateOperationFailed {
                    status: Default::default(),
                    id,
                    started_at,
                    finished_at,
                    message,
                },
            ))
        }
    }
}
