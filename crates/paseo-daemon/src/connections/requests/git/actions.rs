//! What every request has in common that does something to a repository.

use std::sync::Arc;

use paseo_protocol::{
    CheckoutDiffGetResponsePayloadError as WireError,
    CheckoutDiffGetResponsePayloadErrorCode as Code,
};

use super::unknown;
use crate::adapters::git::NotDone;
use crate::connections::Daemon;

/// Does something to the repository of a folder, and then reads its state again.
pub async fn act<T: Send + 'static>(
    daemon: &Arc<Daemon>,
    folder: &str,
    action: impl Future<Output = Result<T, NotDone>> + Send + 'static,
) -> Result<T, WireError> {
    let (daemon, folder) = (Arc::clone(daemon), folder.to_owned());
    // A client that leaves must not stop Git in the middle of its work.
    let work = tokio::spawn(async move {
        // A folder that Paseo made is not part of a repository around it.
        if daemon
            .workspaces
            .is_apart(&daemon.workspaces.absolute(&folder))
        {
            return Err(NotDone::NoRepository(folder));
        }
        let done = action.await?;
        daemon.workspaces.read_again(&folder).await;
        Ok(done)
    });
    match work.await {
        Ok(done) => done.map_err(|error| describe(&error)),
        Err(error) => Err(unknown(&error)),
    }
}

pub fn describe(error: &NotDone) -> WireError {
    let mut described = unknown(error);
    match error {
        NotDone::NoRepository(_) => described.code = Code::NOTGITREPO,
        NotDone::ConflictInBase(..) | NotDone::ConflictHere(..) => {
            described.code = Code::MERGECONFLICT;
        }
        _ => {}
    }
    described
}
