//! Files that a client sends in pieces, beside its messages.

use std::collections::HashMap;
use std::time::Duration;

use paseo_protocol::{
    FileUploadRequest, FileUploadResponse, FileUploadResponsePayload, SessionOutboundMessage,
};
use serde_json::Value;
use tokio::sync::mpsc;

use super::frames::{self, Part};
use super::outbox::Outbox;
use crate::adapters::uploads::{PieceError, Upload, Uploads};

/// A file that stops coming for this long is given up.
const PATIENCE: Duration = Duration::from_secs(10 * 60);
/// Pieces that may wait for the disk. After that the client waits too.
const WAITING: usize = 8;

enum Piece {
    Begin,
    Bytes(Vec<u8>),
    End,
}

enum Step {
    More(Upload),
    Whole(Value),
}

/// The files on their way from one client. They are given up when the client goes.
#[derive(Default)]
pub struct Receiving {
    files: HashMap<String, mpsc::Sender<Piece>>,
}

impl Receiving {
    /// The pieces follow, and then the client gets an answer.
    pub fn begin(&mut self, uploads: &Uploads, request: FileUploadRequest, outbox: &Outbox) {
        let size = u64::try_from(request.size).unwrap_or_default();
        let upload = uploads.begin(&request.file_name, &request.mime_type, size);
        let (sender, pieces) = mpsc::channel(WAITING);
        self.files.retain(|_, sender| !sender.is_closed());
        self.files.insert(request.request_id.clone(), sender);
        tokio::spawn(receive(upload, pieces, request.request_id, outbox.clone()));
    }

    /// Takes a piece. Other bytes, and pieces of a file that nobody announced, are nothing.
    pub async fn take(&mut self, bytes: &[u8]) {
        let Some((request, part)) = frames::read(bytes) else {
            return;
        };
        let piece = match part {
            Part::Begin(_) => Piece::Begin,
            Part::Chunk(bytes) => Piece::Bytes(bytes.to_vec()),
            Part::End => Piece::End,
        };
        if let Some(file) = self.files.get(&request)
            && file.send(piece).await.is_err()
        {
            self.files.remove(&request);
        }
    }
}

async fn receive(
    upload: Upload,
    pieces: mpsc::Receiver<Piece>,
    request_id: String,
    outbox: Outbox,
) {
    let (file, error) = match write(upload, pieces).await {
        Ok(Some(file)) => (serde_json::from_value(file).ok(), None),
        Ok(None) => return,
        Err(error) => (None, Some(error.to_string())),
    };
    let answer = FileUploadResponse {
        r#type: Default::default(),
        payload: FileUploadResponsePayload {
            request_id,
            file,
            error,
        },
    };
    let answer = SessionOutboundMessage::FileUploadResponse(Box::new(answer));
    outbox.send(answer).await;
}

/// `None` if the rest of the file never came.
async fn write(
    mut upload: Upload,
    mut pieces: mpsc::Receiver<Piece>,
) -> Result<Option<Value>, PieceError> {
    loop {
        let Ok(Some(piece)) = tokio::time::timeout(PATIENCE, pieces.recv()).await else {
            return Ok(None);
        };
        // The disk is not waited for here, so that others can go on.
        let step = tokio::task::spawn_blocking(move || {
            match piece {
                Piece::Begin => upload.open()?,
                Piece::Bytes(bytes) => upload.add(&bytes)?,
                Piece::End => return Ok(Step::Whole(upload.finish()?)),
            }
            Ok::<_, PieceError>(Step::More(upload))
        });
        match step.await.map_err(std::io::Error::other)?? {
            Step::Whole(file) => return Ok(Some(file)),
            Step::More(rest) => upload = rest,
        }
    }
}
