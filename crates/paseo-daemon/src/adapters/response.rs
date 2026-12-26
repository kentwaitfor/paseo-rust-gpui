//! Reads the headers that `glab api -i` and `tea api -i` print. Some versions of `tea` print them with the warnings.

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

    /// `name` is in lower case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }

    /// When to ask again after the host wanted us to wait.
    pub fn free_again(&self, now: Timestamp) -> Timestamp {
        let until = self.said_when(now).or_else(|| self.reset());
        within_bounds(until.unwrap_or(now + USUAL_PAUSE), now)
    }

    /// When to ask again if the host answers, but wants no more questions soon.
    pub fn wants_a_break(&self, now: Timestamp) -> Option<Timestamp> {
        let left = self.number("ratelimit-remaining", "x-ratelimit-remaining");
        let is_the_last = left.is_some_and(|left| left <= 1.0);
        let reset = || self.reset().filter(|_| is_the_last);
        let until = self.said_when(now).or_else(reset)?;
        Some(within_bounds(until, now))
    }

    fn said_when(&self, now: Timestamp) -> Option<Timestamp> {
        let after = |seconds: f64| {
            let span = SignedDuration::try_from_secs_f64(seconds);
            span.ok().and_then(|span| now.checked_add(span).ok())
        };
        self.header("retry-after")
            .and_then(|text| match text.parse::<f64>() {
                Ok(seconds) if seconds >= 0.0 => after(seconds),
                _ => {
                    let zoned = rfc2822::parse(text).ok();
                    zoned.map(|zoned| zoned.timestamp())
                }
            })
    }

    /// When the host allows more questions again.
    fn reset(&self) -> Option<Timestamp> {
        let at = self.number("ratelimit-reset", "x-ratelimit-reset");
        Timestamp::from_second(at.filter(|at| *at > 0.0)? as i64).ok()
    }

    /// The first of two headers that is there.
    fn number(&self, name: &str, other: &str) -> Option<f64> {
        self.header(name)
            .or_else(|| self.header(other))?
            .parse()
            .ok()
    }
}

fn within_bounds(until: Timestamp, now: Timestamp) -> Timestamp {
    until.clamp(now + SHORTEST_PAUSE, now + LONGEST_PAUSE)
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

        let wants = |headers: &str| {
            let response = Response::read(&format!("HTTP/1.1 200 OK\n{headers}\n\n"), "");
            let until = response.wants_a_break(now)?;
            Some(until.duration_since(now).as_secs())
        };
        assert_eq!(wants("Retry-After: 20"), Some(20));
        let left = |left: u8| format!("RateLimit-Remaining: {left}\nRateLimit-Reset: {reset}");
        assert_eq!(wants(&left(1)), Some(90));
        assert_eq!(wants(&left(2)), None);
        assert_eq!(wants("RateLimit-Remaining: 0"), None);
        assert_eq!(wants("A: b"), None);
    }
}
