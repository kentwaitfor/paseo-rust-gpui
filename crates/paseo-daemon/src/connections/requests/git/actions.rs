//! What every request has in common that does something to a repository.

use std::sync::Arc;

use paseo_protocol::{
    CheckoutDiffGetResponsePayloadError as WireError,
    CheckoutDiffGetResponsePayloadErrorCode as Code,
};

use super::unknown;
use crate::adapters::git::NotDone;
use crate::connections::Daemon;
use crate::workspaces::Looker;

/// Does something to the repository of a folder, and then reads its state again.
pub async fn act<T: Send + 'static, E: Into<WireError> + Send + 'static>(
    daemon: &Arc<Daemon>,
    folder: &str,
    by: Looker,
    action: impl Future<Output = Result<T, E>> + Send + 'static,
) -> Result<T, WireError> {
    // A folder that Paseo made is not part of a repository around it.
    let there = daemon.workspaces.absolute(folder);
    if daemon.workspaces.is_apart(&there) {
        return Err(NotDone::NoRepository(folder.to_owned()).into());
    }
    finish(daemon, folder, by, action).await
}

/// Does something that changes what is known about a folder, and then reads its state again.
pub async fn finish<T: Send + 'static, E: Into<WireError> + Send + 'static>(
    daemon: &Arc<Daemon>,
    folder: &str,
    by: Looker,
    action: impl Future<Output = Result<T, E>> + Send + 'static,
) -> Result<T, WireError> {
    let (daemon, folder) = (Arc::clone(daemon), folder.to_owned());
    // A client that leaves must not stop Git in the middle of its work.
    let work = tokio::spawn(async move {
        let done = action.await.map_err(Into::into)?;
        daemon.workspaces.look(&folder, by);
        daemon.workspaces.read_again(&folder).await;
        Ok::<_, WireError>(done)
    });
    match work.await {
        Ok(done) => done,
        Err(error) => Err(unknown(&error)),
    }
}

impl From<NotDone> for WireError {
    fn from(error: NotDone) -> Self {
        describe(&error)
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
