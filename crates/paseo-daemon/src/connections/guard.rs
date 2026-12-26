//! Keeps web pages away from the daemon. A page in the user's browser can reach this machine, so
//! the daemon only answers to its own names, and only to pages it knows.

use std::net::IpAddr;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use paseo_core::access::Refusal;
use serde_json::json;
use url::Url;

use super::{Daemon, agent_door, terminal_reports, web_app};

/// The pages of Paseo's desktop app.
const DESKTOP_APP: &str = "paseo://app";

/// Which door a request came through. Nothing that a client sends can change it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Peer {
    Network,
    /// A socket on this machine that the user chose as the daemon's address.
    Socket,
    /// The socket that only the user can open.
    Owner,
}

/// These check for themselves who may use them, or tell nothing.
const OPEN_ROUTES: [&str; 4] = [
    "/ws",
    "/api/health",
    "/api/files/download",
    agent_door::PATH,
];

pub async fn check(
    State(daemon): State<Arc<Daemon>>,
    Extension(peer): Extension<Peer>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok())
        .unwrap_or_default();
    let path = request.uri().path();
    let access = daemon.settings.access();
    let is_allowed = access.host_names.allow(host);
    if path == "/ws" && !host.is_empty() && !is_allowed {
        tracing::warn!(host, "Rejected connection from disallowed host");
        return refuse(StatusCode::FORBIDDEN, "Host not allowed");
    }
    if peer == Peer::Network && !is_allowed {
        return refuse(StatusCode::FORBIDDEN, "Invalid Host header");
    }
    let known = is_known_origin(headers, host, &access.origins);
    if path == "/ws" && !known {
        let origin = headers.get(header::ORIGIN);
        tracing::warn!(host, ?origin, "Rejected connection from origin");
        return refuse(StatusCode::FORBIDDEN, "Origin not allowed");
    }
    // The browser keeps answers without these headers from pages of others.
    let allowed = headers.get(header::ORIGIN).filter(|_| known).cloned();
    let open = peer == Peer::Owner
        || OPEN_ROUTES.contains(&path)
        || (path == terminal_reports::PATH && request.method() == Method::POST)
        || web_app::is_for(request.method(), path)
        || !daemon.passwords.is_set();
    let mut response = if request.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else if open {
        next.run(request).await
    } else {
        let right = match bearer(headers) {
            Some(password) => daemon.passwords.check(password).await,
            None => Err(Refusal::PasswordRequired),
        };
        if right.is_err() {
            let (method, path) = (request.method().as_str(), request.uri().path());
            let has_token = bearer(headers).is_some();
            tracing::warn!(
                path,
                method,
                has_token,
                "Rejected HTTP request with invalid daemon password"
            );
        }
        match right {
            Ok(()) => next.run(request).await,
            Err(Refusal::Throttled) => refuse(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many authentication attempts",
            ),
            Err(_) => refuse(StatusCode::UNAUTHORIZED, "Unauthorized"),
        }
    };
    if let Some(origin) = allowed {
        let methods = HeaderValue::from_static("GET, POST, DELETE, OPTIONS");
        let names = HeaderValue::from_static("Content-Type, Authorization");
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, methods);
        headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, names);
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
            HeaderValue::from_static("true"),
        );
    }
    response
}

pub fn refuse(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

/// The password from the `Authorization` header.
pub fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let mut words = value.split_whitespace();
    let (Some("Bearer"), Some(password), None) = (words.next(), words.next(), words.next()) else {
        return None;
    };
    Some(password.to_owned())
}

/// The first `paseo.bearer.<password>` among the protocols that a WebSocket client offers.
/// Browsers cannot send the other header.
pub fn bearer_protocol(headers: &HeaderMap) -> Option<&str> {
    let offered = headers.get(header::SEC_WEBSOCKET_PROTOCOL)?.to_str().ok()?;
    let mut offered = offered.split(',').map(str::trim);
    offered.find(|name| name.starts_with(BEARER_PROTOCOL))
}

pub const BEARER_PROTOCOL: &str = "paseo.bearer.";

/// Programs send no origin. Pages always do.
fn is_known_origin(headers: &HeaderMap, host: &str, allowed: &[String]) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let own = ["http://", "https://"].map(|scheme| format!("{scheme}{host}"));
    if origin == DESKTOP_APP
        || own.iter().any(|own| own == origin)
        || allowed
            .iter()
            .any(|allowed| allowed == "*" || allowed == origin)
    {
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

pub fn without_port(host: &str) -> &str {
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
    fn a_password_is_found_in_both_places() {
        let with = |name, value: &str| HeaderMap::from_iter([(name, value.parse().unwrap())]);
        let sent = |value| bearer(&with(header::AUTHORIZATION, value));
        assert_eq!(sent(" Bearer  a.b "), Some("a.b".into()));
        for value in ["Bearer", "Bearer a b", "Basic a", "bearer a"] {
            assert_eq!(sent(value), None, "{value}");
        }
        let offered = with(header::SEC_WEBSOCKET_PROTOCOL, "x, paseo.bearer.a.b");
        assert_eq!(bearer_protocol(&offered), Some("paseo.bearer.a.b"));
        assert_eq!(bearer_protocol(&HeaderMap::new()), None);
    }

    #[test]
    fn a_page_from_elsewhere_is_refused() {
        let known = |origin: &str, allowed: &[&str]| {
            let headers = HeaderMap::from_iter([(header::ORIGIN, origin.parse().unwrap())]);
            let allowed: Vec<String> = allowed.iter().map(|&origin| origin.into()).collect();
            is_known_origin(&headers, "127.0.0.1:6869", &allowed)
        };
        assert!(is_known_origin(&HeaderMap::new(), "127.0.0.1:6869", &[]));
        for origin in [
            "paseo://app",
            "http://127.0.0.1:6869",
            "https://127.0.0.1:6869",
            "http://localhost:6869",
        ] {
            assert!(known(origin, &[]), "{origin}");
        }
        for origin in [
            "https://elsewhere.example",
            "http://localhost:3000",
            "null",
            "http://elsewhere.example:6869",
        ] {
            assert!(!known(origin, &["http://localhost:3001"]), "{origin}");
            assert!(known(origin, &[origin]), "{origin}");
            assert!(known(origin, &["*"]), "{origin}");
        }
    }
}
