//! Files that a browser can fetch once, with a token instead of a password.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use tokio::io::{AsyncReadExt, Take};
use tokio::time::Instant;

use super::{Daemon, guard};
use crate::adapters::folder;

/// How long a token is good for.
const LIFE: Duration = Duration::from_secs(60);
const PIECE: usize = 64 * 1024;

/// A file that somebody may fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub path: PathBuf,
    pub name: String,
    pub mime: &'static str,
}

#[derive(Default)]
pub struct Downloads(Mutex<HashMap<String, (Offer, Instant)>>);

impl Downloads {
    /// Returns the token for one download.
    pub fn offer(&self, offer: Offer) -> String {
        let mut offers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        offers.retain(|_, (_, end)| *end > now);
        let token = uuid::Uuid::new_v4().to_string();
        offers.insert(token.clone(), (offer, now + LIFE));
        token
    }

    fn take(&self, token: &str) -> Option<Offer> {
        let mut offers = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (offer, end) = offers.remove(token)?;
        (end > Instant::now()).then_some(offer)
    }
}

pub async fn download(
    State(daemon): State<Arc<Daemon>>,
    Query(query): Query<Vec<(String, String)>>,
) -> Response {
    let mut tokens = query.iter().filter(|(name, _)| name == "token");
    let token = match (tokens.next(), tokens.next()) {
        (Some((_, token)), None) => token.trim(),
        _ => "",
    };
    if token.is_empty() {
        return guard::refuse(StatusCode::BAD_REQUEST, "Missing download token");
    }
    let Some(offer) = daemon.downloads.take(token) else {
        return guard::refuse(StatusCode::FORBIDDEN, "Invalid or expired token");
    };
    let path = offer.path;
    let opened = tokio::task::spawn_blocking(move || folder::plain(&path)).await;
    let Ok(Ok((file, about))) = opened else {
        return guard::refuse(StatusCode::NOT_FOUND, "File not found");
    };
    // No more than the answer promises, also if somebody adds to the file meanwhile.
    let file = tokio::fs::File::from_std(file).take(about.len());
    let headers = [
        (header::CONTENT_TYPE, offer.mime.to_owned()),
        (header::CONTENT_DISPOSITION, disposition(&offer.name)),
        (header::CONTENT_LENGTH, about.len().to_string()),
    ];
    let pieces = futures_util::stream::try_unfold(file, piece);
    (headers, Body::from_stream(pieces)).into_response()
}

async fn piece(
    mut file: Take<tokio::fs::File>,
) -> std::io::Result<Option<(Vec<u8>, Take<tokio::fs::File>)>> {
    let mut bytes = vec![0; PIECE];
    let read = file.read(&mut bytes).await?;
    bytes.truncate(read);
    Ok((read > 0).then_some((bytes, file)))
}

/// Tells a browser to save a file under its name (RFC 6266). A name that is not plain ASCII comes
/// a second time in a form that every browser reads.
fn disposition(name: &str) -> String {
    let mut plain = String::new();
    for letter in name.chars() {
        match letter {
            '"' | '\\' => plain.extend(['\\', letter]),
            ' '..='~' => plain.push(letter),
            _ => plain.extend(std::iter::repeat_n('?', letter.len_utf16())),
        }
    }
    let is_plain = name.bytes().all(|byte| matches!(byte, b' '..=b'~'));
    // A browser would read this as an escaped letter.
    let looks_escaped = name.as_bytes().windows(3).any(|three| {
        three[0] == b'%' && three[1].is_ascii_hexdigit() && three[2].is_ascii_hexdigit()
    });
    let plain = format!("attachment; filename=\"{plain}\"");
    if is_plain && !looks_escaped {
        return plain;
    }
    let mut whole = String::new();
    for byte in name.bytes() {
        match byte {
            b'-' | b'_' | b'.' | b'!' | b'~' => whole.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => whole.push(byte.into()),
            _ => whole.push_str(&format!("%{byte:02X}")),
        }
    }
    format!("{plain}; filename*=UTF-8''{whole}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_survives_every_browser() {
        for (name, rest) in [
            ("report.txt", r#""report.txt""#),
            ("café.txt", r#""caf?.txt"; filename*=UTF-8''caf%C3%A9.txt"#),
            (
                "report-📄.txt",
                r#""report-??.txt"; filename*=UTF-8''report-%F0%9F%93%84.txt"#,
            ),
            (r#"say "hi" \ bye.txt"#, r#""say \"hi\" \\ bye.txt""#),
            (
                "100%25 done.txt",
                r#""100%25 done.txt"; filename*=UTF-8''100%2525%20done.txt"#,
            ),
            (
                "l'été (1)*.txt",
                r#""l'?t? (1)*.txt"; filename*=UTF-8''l%27%C3%A9t%C3%A9%20%281%29%2A.txt"#,
            ),
        ] {
            assert_eq!(disposition(name), format!("attachment; filename={rest}"));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_token_works_once_and_not_for_long() {
        let downloads = Downloads::default();
        let offer = Offer {
            path: "/a".into(),
            name: "a".into(),
            mime: "text/plain",
        };
        let token = downloads.offer(offer.clone());
        assert_eq!(downloads.take(&token), Some(offer.clone()));
        assert_eq!(downloads.take(&token), None);
        let token = downloads.offer(offer);
        tokio::time::advance(LIFE).await;
        assert_eq!(downloads.take(&token), None);
    }
}
