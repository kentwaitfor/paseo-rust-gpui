//! Commits.

use std::sync::Arc;

use paseo_protocol::{
    CheckoutCommitRequest, CheckoutCommitResponse, CheckoutCommitResponsePayload,
    SessionInboundMessage as Request, SessionOutboundMessage as Answer,
};

use super::Reply;
use super::actions::act;
use crate::adapters::git;
use crate::connections::agent_requests::on_screen;
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, wording};

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    let answer = match request {
        Request::CheckoutCommitRequest(request) => {
            Answer::CheckoutCommitResponse(Box::new(commit(daemon, *request, outbox).await))
        }
        other => return Err(other),
    };
    Ok(answer.into())
}

async fn commit(
    daemon: &Arc<Daemon>,
    request: CheckoutCommitRequest,
    outbox: &Outbox,
) -> CheckoutCommitResponse {
    let folder = request.cwd.clone();
    let looks_at = on_screen(outbox);
    let given = request.message.unwrap_or_default().trim().to_owned();
    let all = request.add_all != Some(false);
    let asking = Arc::clone(daemon);
    let work = async move {
        git::need_repository(&folder).await?;
        let message = match given.is_empty() {
            true => wording::message(&asking, &folder, looks_at.as_deref()).await?,
            false => given,
        };
        git::commit(&folder, &message, all).await
    };
    let error = act(daemon, &request.cwd, outbox.looker(), work).await.err();
    CheckoutCommitResponse {
        r#type: Default::default(),
        payload: CheckoutCommitResponsePayload {
            cwd: request.cwd,
            success: error.is_none(),
            error,
            request_id: request.request_id,
        },
    }
}
