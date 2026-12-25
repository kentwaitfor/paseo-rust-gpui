use paseo_protocol::{
    FileDownloadTokenRequest, FileDownloadTokenResponse, FileDownloadTokenResponsePayload,
    SessionOutboundMessage as Answer,
};

use super::{Places, Refusal, aside};
use crate::adapters::folder;
use crate::connections::Daemon;
use crate::connections::downloads::Offer;
use crate::connections::outbox::Outbox;

/// Offers a file for one download.
pub async fn offer(daemon: &Daemon, request: FileDownloadTokenRequest, outbox: &Outbox) -> Answer {
    let folder = request.cwd.trim();
    let mut payload = FileDownloadTokenResponsePayload {
        cwd: folder.into(),
        path: request.path,
        token: None,
        file_name: None,
        mime_type: None,
        size: None,
        error: None,
        request_id: request.request_id,
    };
    let found = if folder.is_empty() {
        payload.cwd.clone_from(&request.cwd);
        Err(Refusal::NoFolder)
    } else {
        let places = Places::new(daemon, folder, &payload.path, outbox);
        aside(move || {
            let place = places.find()?;
            let about = folder::open(&place, false)?.about;
            let offer = Offer {
                path: place.real().to_owned(),
                name: place.last_name(),
                mime: about.mime,
            };
            Ok((about, offer))
        })
        .await
    };
    match found {
        Ok((about, offer)) => {
            payload.path = about.name;
            payload.file_name = Some(offer.name.clone());
            payload.mime_type = Some(about.mime.into());
            payload.size = Some((about.size as f64).into());
            payload.token = Some(daemon.downloads.offer(offer));
        }
        Err(refusal) => payload.error = Some(refusal.to_string()),
    }
    Answer::FileDownloadTokenResponse(Box::new(FileDownloadTokenResponse {
        r#type: Default::default(),
        payload,
    }))
}
