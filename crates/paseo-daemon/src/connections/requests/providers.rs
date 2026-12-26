//! What the providers offer, and how much of it was used.

use std::sync::Arc;

use paseo_protocol::SessionInboundMessage as Request;

use super::{Reply, failed};
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, program_requests, provider_requests, settings};

/// Gives the request back if it is about something else.
pub async fn answer(
    daemon: &Arc<Daemon>,
    request: Request,
    text: &str,
    outbox: &Outbox,
) -> Result<Reply, Request> {
    let answer = match request {
        Request::ListProviderModelsRequest(request) => {
            provider_requests::models(daemon, *request).await
        }
        Request::ListProviderModesRequest(request) => {
            provider_requests::modes(daemon, *request).await
        }
        Request::ListCommandsRequest(request) => {
            provider_requests::commands(daemon, *request).await
        }
        Request::ProviderControlsListRequest(request) => {
            provider_requests::controls(daemon, *request).await
        }
        Request::ListProviderFeaturesRequest(request) => {
            provider_requests::features(daemon, *request).await
        }
        Request::ListAvailableProvidersRequest(request) => {
            provider_requests::available(daemon, *request).await
        }
        Request::GetProvidersSnapshotRequest(request) => {
            provider_requests::list(daemon, *request, outbox.form)
        }
        Request::RefreshProvidersSnapshotRequest(request) => {
            provider_requests::refresh(daemon, *request).await
        }
        Request::ProviderInstallationInspectRequest(request) => {
            provider_requests::inspect(daemon, *request).await
        }
        Request::ProviderInstallationCheckUpdatesRequest(request) => {
            program_requests::check(daemon, *request).await
        }
        Request::ProviderInstallationUpdateRequest(request) => {
            program_requests::update(daemon, *request)
        }
        Request::ProviderDiagnosticRequest(request) => {
            provider_requests::report(daemon, *request).await
        }
        Request::UsageListReportsRequest(request) => settings::usage(*request),
        Request::ProviderUsageListRequest(_) => {
            let error = settings::NO_USAGE.into();
            return Ok(failed(text, "provider_usage_list_failed", error).into());
        }
        other => return Err(other),
    };
    Ok(answer.into())
}
