//! Files in a folder.

use std::sync::Arc;

use paseo_protocol::SessionInboundMessage as Request;

use super::{Reply, not_done};
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, file_requests, subscription_id};

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    Ok(match request {
        Request::FileExplorerRequest(request) => file_requests::explore(daemon, *request, outbox)
            .await
            .into(),
        Request::FsFileSubscribeRequest(request) => {
            let named = request.subscription_id.as_deref();
            if let Err(refusal) = subscription_id::allow(outbox.form, named) {
                return Ok(not_done(text, &refusal.to_string()).into());
            }
            file_requests::follow(daemon, *request, outbox).await;
            Reply::Nothing
        }
        Request::FsFileUnsubscribeRequest(request) => {
            outbox.release(&request.subscription_id);
            file_requests::unfollowed(*request).into()
        }
        Request::FsFileWriteRequest(request) => {
            file_requests::write(daemon, *request, outbox).await.into()
        }
        Request::FsEntryCreateRequest(request) => {
            file_requests::make(daemon, *request, outbox).await.into()
        }
        Request::FsEntryRenameRequest(request) => {
            file_requests::rename(daemon, *request, outbox).await.into()
        }
        Request::FsEntryDuplicateRequest(request) => {
            file_requests::duplicate(daemon, *request, outbox)
                .await
                .into()
        }
        Request::FsEntryDeleteRequest(request) => {
            file_requests::delete(daemon, *request, outbox).await.into()
        }
        Request::FileDownloadTokenRequest(request) => {
            file_requests::offer(daemon, *request, outbox).await.into()
        }
        Request::DirectorySuggestionsRequest(request) => {
            file_requests::suggest(daemon, *request, outbox)
                .await
                .into()
        }
        other => return Err(other),
    })
}
