//! Pictures that a tool gave back. They go into files, so that the conversation stays small.

use std::path::{Path, PathBuf};

use base64::Engine;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use paseo_core::timeline::Item;
use sha2::{Digest, Sha256};

use super::super::files::{private_folder, write_private};

/// Where Paseo keeps the pictures, inside of its home.
const FOLDER: &str = "paseo-attachments";
const LIMIT: usize = 128 * 1024 * 1024;

const LENIENT: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

/// The message that shows a picture after its tool call.
pub async fn shown(home: &Path, uri: &str, mime: &str, call: &str, index: usize) -> Item {
    let (folder, uri, mime) = (home.join(FOLDER), uri.to_owned(), mime.to_owned());
    let kept = tokio::task::spawn_blocking(move || keep(&folder, &uri, &mime)).await;
    let text = match kept {
        Ok(Ok(path)) => format!("\n\n![Image](file://{})\n\n", encoded(&path)),
        Ok(Err(error)) => {
            tracing::warn!(error, "a picture of OpenCode was not kept");
            OMITTED.into()
        }
        Err(error) => {
            tracing::error!(%error, "a picture of OpenCode was not kept");
            OMITTED.into()
        }
    };
    Item::AssistantMessage {
        text,
        message_id: Some(format!("tool-image:{}:{index}", call.trim())),
    }
}

const OMITTED: &str =
    "Image output was omitted because it was not available as a file path or URL.";

/// Writes the picture down under a name that depends on its content.
fn keep(folder: &Path, uri: &str, mime: &str) -> Result<PathBuf, String> {
    let head = uri.strip_prefix("data:").and_then(|uri| {
        let (mime, data) = uri.split_once(";base64,")?;
        (mime.len() < 251).then_some((mime, data))
    });
    let (mime, data) = head.unwrap_or((mime, uri));
    if data.len() > LIMIT.div_ceil(3) * 4 {
        return Err("too large".into());
    }
    let letters = data.bytes().take_while(|byte| *byte != b'=');
    let mut letters: Vec<_> = letters
        .filter_map(|byte| match byte {
            b'-' => Some(b'+'),
            b'_' => Some(b'/'),
            byte if byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/') => Some(byte),
            _ => None,
        })
        .collect();
    if letters.len() % 4 == 1 {
        letters.pop();
    }
    let bytes = LENIENT.decode(letters).map_err(|error| error.to_string())?;
    let name = Sha256::digest(&bytes);
    let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
    let extension = match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "image/tiff" => "tiff",
        _ => "bin",
    };
    let path = folder.join(format!("{name}.{extension}"));
    if !path.exists() {
        private_folder(folder).map_err(|error| error.to_string())?;
        write_private(&path, bytes).map_err(|error| error.to_string())?;
    }
    Ok(path)
}

/// The path as a part of a link in Markdown, like JavaScript's `encodeURIComponent` with a
/// backslash before each closing bracket.
fn encoded(path: &Path) -> String {
    let mut text = String::new();
    for byte in path.to_string_lossy().bytes() {
        match byte {
            b')' => text.push_str("\\)"),
            b'/' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' => {
                text.push(byte.into());
            }
            byte if byte.is_ascii_alphanumeric() => text.push(byte.into()),
            byte => text.push_str(&format!("%{byte:02X}")),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::super::super::files::TestFolder;
    use super::*;

    #[tokio::test]
    async fn a_picture_becomes_a_link_to_a_file() {
        let home = TestFolder::new();
        // The line break and the missing padding are fine.
        let item = shown(&home.0, "data:image/png;base64,aGV\nsbG8", "", " c1 ", 2).await;
        let Item::AssistantMessage { text, message_id } = item else {
            panic!("not a message");
        };
        assert_eq!(message_id.as_deref(), Some("tool-image:c1:2"));
        let name = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824.png";
        assert!(text.starts_with("\n\n![Image](file:///") && text.contains(name));
        let kept = std::fs::read(home.0.join(FOLDER).join(name)).unwrap();
        assert_eq!(kept, b"hello");
    }

    #[test]
    fn a_link_survives_odd_names() {
        let path = Path::new("/top/a b/(ü)");
        assert_eq!(encoded(path), "/top/a%20b/(%C3%BC\\)");
    }
}
