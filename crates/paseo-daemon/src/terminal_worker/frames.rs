//! Messages on the worker's socket: the length in four bytes, and then JSON.

use std::io;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt};

/// More is a mistake, and must not take all memory.
const LONGEST: usize = 256 * 1024 * 1024;

pub fn frame(message: &impl Serialize) -> io::Result<Vec<u8>> {
    let mut frame = vec![0; 4];
    serde_json::to_writer(&mut frame, message)?;
    let length = u32::try_from(frame.len() - 4).unwrap_or(u32::MAX);
    if length as usize > LONGEST {
        return Err(io::Error::other(
            "a message to a terminal worker is too long",
        ));
    }
    frame[..4].copy_from_slice(&length.to_be_bytes());
    Ok(frame)
}

/// `None` at the end.
pub async fn read<T: DeserializeOwned>(
    from: &mut (impl AsyncRead + Unpin),
) -> io::Result<Option<T>> {
    let mut length = [0; 4];
    match from.read_exact(&mut length).await {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        read => read?,
    };
    let length = u32::from_be_bytes(length) as usize;
    if length > LONGEST {
        return Err(io::Error::other(
            "a message of a terminal worker is too long",
        ));
    }
    let mut message = Vec::new();
    // Grows with what comes, whatever the length says.
    from.take(length as u64).read_to_end(&mut message).await?;
    Ok(Some(serde_json::from_slice(&message)?))
}
