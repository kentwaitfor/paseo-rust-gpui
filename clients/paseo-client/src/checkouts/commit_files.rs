//! What a single commit changed in a file.

use paseo_protocol::{
    CheckoutCommitFileDiffRequest, CheckoutCommitFileDiffResponsePayload,
    CheckoutDiffGetResponsePayloadFilesItem,
};

use super::status::refused;
use crate::questions::Failure;

/// The question for one file of a commit.
pub fn file(cwd: &str, sha: &str, path: &str) -> CheckoutCommitFileDiffRequest {
    CheckoutCommitFileDiffRequest {
        r#type: Default::default(),
        cwd: cwd.to_owned(),
        sha: sha.to_owned(),
        path: path.to_owned(),
        request_id: String::new(),
    }
}

/// The answer to [`file`]. `None` if the daemon has no text to show, for example of a picture.
pub fn changed(
    answer: &CheckoutCommitFileDiffResponsePayload,
) -> Result<Option<&CheckoutDiffGetResponsePayloadFilesItem>, Failure> {
    match &answer.error {
        Some(error) => Err(refused(error)),
        None => Ok(answer.file.as_ref()),
    }
}
