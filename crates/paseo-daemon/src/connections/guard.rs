//! Keeps web pages away from the daemon. A page in the user's browser can reach this machine, so
//! the daemon only answers to its own names, and only to pages it knows.

use std::net::IpAddr;

use axum::Json;
use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use url::Url;

/// Pages of the original's web app and desktop app.
const KNOWN_ORIGINS: [&str; 2] = ["https://app.paseo.sh", "paseo://app"];

pub async fn check(request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or_default();
    if !is_own_name(host) {
        let error = Json(json!({ "error": "Invalid Host header" }));
        return (StatusCode::FORBIDDEN, error).into_response();
    }
    if !is_known_origin(headers, host) {
        return StatusCode::FORBIDDEN.into_response();
    }
    next.run(request).await
}

/// An IP address is safe: a page can only point a name it owns at this machine.
fn is_own_name(host: &str) -> bool {
    let name = without_port(host).to_lowercase();
    name == "localhost"
        || name.ends_with(".localhost")
        || name.trim_matches(['[', ']']).parse::<IpAddr>().is_ok()
}

/// Programs send no origin. Pages always do.
fn is_known_origin(headers: &HeaderMap, host: &str) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    if KNOWN_ORIGINS.contains(&origin) || origin == format!("http://{host}") {
        return true;
    }
    // Another loopback name on the daemon's own port is the daemon itself.
    let Some(url) = Url::parse(origin).ok().filter(|url| url.scheme() == "http") else {
        return false;
    };
    let name = url.host_str().unwrap_or_default();
    let port = url
        .port()
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let host_port = &host[without_port(host).len()..];
    is_loopback(name) && is_loopback(without_port(host)) && port == host_port
}

fn is_loopback(name: &str) -> bool {
    name == "localhost"
        || name
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback())
}

fn without_port(host: &str) -> &str {
    match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) && !name.is_empty() => {
            // An IPv6 address without a port also has colons.
            if name.contains(':') && !name.ends_with(']') {
                host
            } else {
                name
            }
        }
        _ => host,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_answers_to_its_own_names() {
        for host in [
            "localhost:6869",
            "127.0.0.1:6869",
            "[::1]:6869",
            "a.localhost",
            "192.168.1.5:6869",
        ] {
            assert!(is_own_name(host), "{host}");
        }
        for host in ["", "evil.example:6869", "localhost.evil.example"] {
            assert!(!is_own_name(host), "{host}");
        }
    }

    #[test]
    fn a_page_from_elsewhere_is_refused() {
        let known = |origin: &str| {
            let headers = HeaderMap::from_iter([(header::ORIGIN, origin.parse().unwrap())]);
            is_known_origin(&headers, "127.0.0.1:6869")
        };
        assert!(is_known_origin(&HeaderMap::new(), "127.0.0.1:6869"));
        for origin in [
            "https://app.paseo.sh",
            "http://127.0.0.1:6869",
            "http://localhost:6869",
        ] {
            assert!(known(origin), "{origin}");
        }
        for origin in [
            "https://evil.example",
            "http://localhost:3000",
            "null",
            "http://evil.example:6869",
        ] {
            assert!(!known(origin), "{origin}");
        }
    }
}
