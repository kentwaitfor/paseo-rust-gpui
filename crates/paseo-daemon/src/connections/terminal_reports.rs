//! The address where programs in terminals report what they do. Only this machine reaches it, and
//! each terminal has a token of its own, so it asks for no password.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use axum::Extension;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, post};
use paseo_terminals::{Id, Reported};
use serde::Deserialize;

use super::{Daemon, guard};

pub const PATH: &str = "/api/terminal-activity";
/// The longest report that Paseo reads.
const LONGEST: usize = 100 * 1024;

pub fn route() -> MethodRouter<Arc<Daemon>> {
    post(serve).layer(DefaultBodyLimit::max(LONGEST))
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    terminal_id: String,
    token: String,
    state: Told,
}

/// How the hooks of agents name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Told {
    Running,
    Idle,
    NeedsInput,
}

impl From<Told> for Reported {
    fn from(told: Told) -> Self {
        match told {
            Told::Running => Self::Working,
            Told::Idle => Self::Idle,
            Told::NeedsInput => Self::Attention,
        }
    }
}

async fn serve(
    State(daemon): State<Arc<Daemon>>,
    address: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let forbidden = || guard::refuse(StatusCode::FORBIDDEN, "Forbidden");
    // The user's own socket has no address, and Paseo refuses it too.
    if !address.is_some_and(|address| is_this_machine(address.0.0.ip())) {
        return forbidden();
    }
    let report = match read(&headers, &body) {
        Ok(report) => report,
        Err(refused) => return refused,
    };
    let id = Id::new(&report.terminal_id);
    let terminals = &daemon.terminals;
    let told = terminals.report(&id, &report.token, report.state.into());
    match told.await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        // The same for a terminal that is not there, so that nobody learns which ones are.
        Ok(false) => forbidden(),
        Err(error) => {
            tracing::warn!(%error, "a terminal's program could not report");
            let reason = "Failed to update terminal activity";
            guard::refuse(StatusCode::INTERNAL_SERVER_ERROR, reason)
        }
    }
}

fn is_this_machine(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    ip == Ipv4Addr::LOCALHOST || ip == Ipv6Addr::LOCALHOST
}

fn read(headers: &HeaderMap, body: &[u8]) -> Result<Report, Response> {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let invalid = || guard::refuse(StatusCode::BAD_REQUEST, "Invalid terminal activity report");
    let kind = text(header::CONTENT_TYPE).unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    if !kind.eq_ignore_ascii_case("application/json") {
        return Err(invalid());
    }
    let encoding = text(header::CONTENT_ENCODING).unwrap_or("identity");
    if !encoding.eq_ignore_ascii_case("identity") {
        let reason = "Compressed reports are not supported";
        return Err(guard::refuse(StatusCode::UNSUPPORTED_MEDIA_TYPE, reason));
    }
    let report = serde_json::from_slice::<Report>(body).map_err(|_| invalid())?;
    match report.terminal_id.is_empty() || report.token.is_empty() {
        true => Err(invalid()),
        false => Ok(report),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_is_plain_json() {
        let read = |kind: &str, encoding: &str, body: &str| {
            let headers = HeaderMap::from_iter([
                (header::CONTENT_TYPE, kind.parse().unwrap()),
                (header::CONTENT_ENCODING, encoding.parse().unwrap()),
            ]);
            read(&headers, body.as_bytes()).map_err(|refused| refused.status().as_u16())
        };
        let json = "application/json; charset=utf-8";
        let good = r#"{"terminalId":"t","token":"k","state":"needs-input","more":1}"#;
        let expected = Report {
            terminal_id: "t".into(),
            token: "k".into(),
            state: Told::NeedsInput,
        };
        assert_eq!(read(json, "identity", good), Ok(expected));
        assert_eq!(read("text/plain", "identity", good), Err(400));
        assert_eq!(read(json, "gzip", good), Err(415));
        for bad in [
            "",
            "[]",
            r#"{"terminalId":"","token":"k","state":"idle"}"#,
            r#"{"terminalId":"t","token":"","state":"idle"}"#,
            r#"{"terminalId":"t","token":"k","state":"working"}"#,
        ] {
            assert_eq!(read(json, "identity", bad), Err(400), "{bad}");
        }
    }

    #[test]
    fn only_this_machine_reports() {
        for (ip, expected) in [
            ("127.0.0.1", true),
            ("::1", true),
            ("::ffff:127.0.0.1", true),
            ("192.168.1.5", false),
            ("::", false),
        ] {
            assert_eq!(is_this_machine(ip.parse().unwrap()), expected, "{ip}");
        }
    }
}
