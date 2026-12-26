//! Schedules: making, looking at, changing and running them.

use std::sync::Arc;

use paseo_protocol::{
    ScheduleCreateResponse, ScheduleCreateResponsePayload, ScheduleDeleteResponse,
    ScheduleDeleteResponsePayload, ScheduleInspectResponse, ScheduleInspectResponsePayload,
    ScheduleListResponse, ScheduleListResponsePayload, ScheduleLogsResponse,
    ScheduleLogsResponsePayload, SchedulePauseResponse, SchedulePauseResponsePayload,
    ScheduleResumeResponse, ScheduleResumeResponsePayload, ScheduleRunOnceResponse,
    ScheduleRunOnceResponsePayload, ScheduleUpdateResponse, ScheduleUpdateResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage,
};

use super::{Reply, failed};
use crate::connections::Daemon;
use crate::connections::outbox::Outbox;
use crate::schedules::form::{draft, shown, shown_run, summary, update};

/// Puts what was found into the answer of a request.
macro_rules! answer {
    ($response:ident, $payload:ident, $id:expr, $field:ident: $value:expr) => {
        SessionOutboundMessage::$response(Box::new($response {
            r#type: Default::default(),
            payload: $payload {
                request_id: $id,
                $field: $value,
                error: None,
            },
        }))
    };
}

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    _: &Outbox,
) -> Result<Reply, Request> {
    let schedules = &daemon.schedules;
    let answered = match request {
        Request::ScheduleCreate(request) => {
            let id = request.request_id.clone();
            let made = schedules.create(draft(*request)).await;
            made.map(|made| {
                answer!(ScheduleCreateResponse, ScheduleCreateResponsePayload, id,
                    schedule: Some(summary(&made)))
            })
        }
        Request::ScheduleList(request) => {
            let all = schedules.list().await;
            let id = request.request_id;
            Ok(
                answer!(ScheduleListResponse, ScheduleListResponsePayload, id,
                schedules: all.iter().map(summary).collect()),
            )
        }
        Request::ScheduleInspect(request) => {
            let found = schedules.inspect(&request.schedule_id).await;
            found.map(|found| {
                answer!(ScheduleInspectResponse, ScheduleInspectResponsePayload,
                    request.request_id, schedule: Some(shown(&found)))
            })
        }
        Request::ScheduleLogs(request) => {
            let runs = schedules.runs(&request.schedule_id).await;
            runs.map(|runs| {
                answer!(ScheduleLogsResponse, ScheduleLogsResponsePayload,
                    request.request_id, runs: runs.iter().map(shown_run).collect())
            })
        }
        Request::SchedulePause(request) => {
            let paused = schedules.pause(&request.schedule_id).await;
            paused.map(|paused| {
                answer!(SchedulePauseResponse, SchedulePauseResponsePayload,
                    request.request_id, schedule: Some(summary(&paused)))
            })
        }
        Request::ScheduleResume(request) => {
            let resumed = schedules.resume(&request.schedule_id).await;
            resumed.map(|resumed| {
                answer!(ScheduleResumeResponse, ScheduleResumeResponsePayload,
                    request.request_id, schedule: Some(summary(&resumed)))
            })
        }
        Request::ScheduleDelete(request) => {
            let deleted = schedules.delete(&request.schedule_id).await;
            deleted.map(|()| {
                answer!(ScheduleDeleteResponse, ScheduleDeleteResponsePayload,
                    request.request_id, schedule_id: request.schedule_id)
            })
        }
        Request::ScheduleRunOnce(request) => {
            let run = schedules.run_once(&request.schedule_id).await;
            run.map(|run| {
                answer!(ScheduleRunOnceResponse, ScheduleRunOnceResponsePayload,
                    request.request_id, schedule: Some(shown(&run)))
            })
        }
        Request::ScheduleUpdate(request) => {
            let (id, schedule) = (request.request_id.clone(), request.schedule_id.clone());
            let updated = schedules.update(&schedule, update(*request)).await;
            updated.map(|updated| {
                answer!(ScheduleUpdateResponse, ScheduleUpdateResponsePayload, id,
                    schedule: Some(shown(&updated)))
            })
        }
        other => return Err(other),
    };
    Ok(match answered {
        Ok(answer) => answer.into(),
        Err(error) => {
            tracing::error!(%error, "a request about schedules failed");
            failed(text, "schedule_request_failed", error.to_string()).into()
        }
    })
}
