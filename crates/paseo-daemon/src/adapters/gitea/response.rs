//! Reads the headers that `tea api -i` prints. Some versions print them with the answer, others with the warnings.

use std::collections::HashMap;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp, fmt::rfc2822};

const SHORTEST_PAUSE: Duration = Duration::from_secs(1);
const LONGEST_PAUSE: Duration = Duration::from_secs(15 * 60);
/// If the host does not say how long.
const USUAL_PAUSE: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct Response {
    /// `None` if there were no headers.
    pub status: Option<u16>,
    /// The names are in lower case.
    headers: HashMap<String, String>,
    pub body: String,
}

impl Response {
    pub fn read(answer: &str, said: &str) -> Self {
        let response = Self::parse(answer);
        if response.status.is_some() {
            return response;
        }
        // A warning about a proxy can come before the headers.
        let start = lines_from(said).find(|text| status_of(text).is_some());
        Self {
            body: answer.trim().to_owned(),
            ..Self::parse(start.unwrap_or_default())
        }
    }

    /// There can be more than one set of headers, such as after `100 Continue`. The last one counts.
    fn parse(text: &str) -> Self {
        let mut response = Self::default();
        let mut rest = text.trim_start();
        while let Some(status) = status_of(rest) {
            let (head, after) = split_head(rest);
            response.status = Some(status);
            response.headers = headers_in(head);
            rest = after;
        }
        response.body = rest.trim().to_owned();
        response
    }

    /// When to ask again after the host wanted us to wait.
    pub fn free_again(&self, now: Timestamp) -> Timestamp {
        let after = |seconds: f64| {
            let span = SignedDuration::try_from_secs_f64(seconds);
            span.ok().and_then(|span| now.checked_add(span).ok())
        };
        let number = |name: &str| self.headers.get(name)?.parse::<f64>().ok();
        let said = self.headers.get("retry-after");
        let said = said.and_then(|text| match text.parse::<f64>() {
            Ok(seconds) if seconds >= 0.0 => after(seconds),
            _ => {
                let zoned = rfc2822::parse(text).ok();
                zoned.map(|zoned| zoned.timestamp())
            }
        });
        let reset = || {
            let at = number("ratelimit-reset").or_else(|| number("x-ratelimit-reset"));
            let at = at.filter(|at| *at > 0.0)?;
            Timestamp::from_second(at as i64).ok()
        };
        let until = said.or_else(reset).unwrap_or(now + USUAL_PAUSE);
        until.clamp(now + SHORTEST_PAUSE, now + LONGEST_PAUSE)
    }
}

/// The first status in a text.
pub fn status_in(text: &str) -> Option<u16> {
    lines_from(text).find_map(status_of)
}

/// The text from each of its lines on.
fn lines_from(text: &str) -> impl Iterator<Item = &str> {
    let breaks = text.match_indices('\n').map(|(at, _)| at + 1);
    std::iter::once(0).chain(breaks).map(|at| &text[at..])
}

/// The number in a first line such as `HTTP/1.1 200 OK`.
fn status_of(text: &str) -> Option<u16> {
    let line = text.lines().next()?;
    let mut words = line.strip_prefix("HTTP/")?.split_whitespace();
    let version = words.next()?;
    let is_version = version
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    let status = words.next().filter(|word| is_version && word.len() == 3)?;
    status.parse().ok()
}

/// The lines up to the first empty one, and what comes after it.
fn split_head(text: &str) -> (&str, &str) {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']).is_empty() {
            return (&text[..at], &text[at + line.len()..]);
        }
        at += line.len();
    }
    (text, "")
}

fn headers_in(head: &str) -> HashMap<String, String> {
    let mut headers = HashMap::<String, String>::new();
    for (name, value) in head.lines().skip(1).filter_map(|line| line.split_once(':')) {
        let (name, value) = (name.trim().to_lowercase(), value.trim());
        if name.is_empty() {
            continue;
        }
        let known = headers.entry(name).or_default();
        if !known.is_empty() {
            known.push_str(", ");
        }
        known.push_str(value);
    }
    headers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_found_wherever_tea_prints_them() {
        let with = Response::read(
            "HTTP/1.1 100 Continue\r\n\r\nHTTP/2 200 OK\r\nA: b\r\n\r\n[1]\n",
            "",
        );
        assert_eq!((with.status, &*with.body), (Some(200), "[1]"));
        assert_eq!(with.headers["a"], "b");
        let apart = Response::read("{}", "NOTE: a proxy\nHTTP/1.1 404 Not Found\nX: 1\n");
        assert_eq!((apart.status, &*apart.body), (Some(404), "{}"));
        let none = Response::read("[]", "HTTP is nice");
        assert_eq!((none.status, &*none.body), (None, "[]"));
        assert_eq!(status_in("a\nHTTP/1.1 201 Created"), Some(201));
    }

    #[test]
    fn a_host_can_say_how_long_to_wait() {
        let now: Timestamp = "2026-01-01T00:00:00Z".parse().unwrap();
        let waits = |header: &str| {
            let response = Response::read(&format!("HTTP/1.1 429 No\n{header}\n\n"), "");
            response.free_again(now).duration_since(now).as_secs()
        };
        assert_eq!(waits("Retry-After: 20"), 20);
        assert_eq!(waits("Retry-After: 0"), 1);
        assert_eq!(waits("Retry-After: 99999"), 900);
        assert_eq!(waits("Retry-After: Thu, 01 Jan 2026 00:02:00 GMT"), 120);
        let reset = now.as_second() + 90;
        assert_eq!(waits(&format!("X-RateLimit-Reset: {reset}")), 90);
        assert_eq!(waits("A: b"), 60);
    }
}
