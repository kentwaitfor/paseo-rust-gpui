//! Serves Paseo's web app from a folder, so that a browser needs nothing but the daemon's address.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use self::encoding::Encoding;
use super::{Daemon, guard};
use crate::config::Access;

mod encoding;

const INDEX: &str = "index.html";
/// These belong to programs that talk to the daemon.
const NOT_PAGES: [&str; 4] = ["/api", "/mcp", "/_internal", "/public"];
/// Descriptions for programs. A program must hear that one is missing, and not get a page.
const WELL_KNOWN: &str = "/.well-known";

/// Where the web app is, and how browsers reach it.
pub struct WebApp {
    /// `None` if the daemon does not serve it.
    pub folder: Option<PathBuf>,
}

/// Whether a request is for the web app. Its files are no secret, so they need no password.
pub fn is_for(method: &Method, path: &str) -> bool {
    (method == Method::GET || method == Method::HEAD)
        && !NOT_PAGES.iter().any(|prefix| is_under(path, prefix))
}

fn is_under(path: &str, prefix: &str) -> bool {
    let rest = path.strip_prefix(prefix);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Answers every request that nothing else takes.
pub async fn serve(State(daemon): State<Arc<Daemon>>, request: Request) -> Response {
    answer(
        &daemon.web_app,
        &daemon.settings.access(),
        &daemon.identity.host_name,
        &request.into_parts().0,
    )
    .await
}

/// `label` is what the app calls this daemon.
async fn answer(app: &WebApp, access: &Access, label: &str, request: &Parts) -> Response {
    let path = request.uri.path();
    let Some(folder) = &app.folder else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !is_for(&request.method, path) {
        return StatusCode::NOT_FOUND.into_response();
    }
    let is_known = is_under(path, WELL_KNOWN);
    let Some(file) = find(folder, path, !is_known).await else {
        return match is_known {
            true => guard::refuse(StatusCode::NOT_FOUND, "Not found"),
            false => StatusCode::NOT_FOUND.into_response(),
        };
    };
    let head = request.method == Method::HEAD;
    if is_index(&file) {
        let address = request.extensions.get::<ConnectInfo<SocketAddr>>();
        let address = address.map(|address| address.0.ip());
        let secure = access.proxies.trust(address) && is_secure(&request.headers);
        let hint = hint(&request.headers, secure, label);
        index(&file, &hint, head).await
    } else {
        asset(&file, &request.headers, head).await
    }
}

/// The file for a path. Every page of the app has the same file, so with `is_page` an unknown path
/// gets that one.
async fn find(folder: &Path, path: &str, is_page: bool) -> Option<PathBuf> {
    let mut file = folder.as_os_str().to_owned();
    file.push(normal(path));
    let mut file = PathBuf::from(file);
    let found = tokio::fs::metadata(&file).await;
    if found.is_ok_and(|found| found.is_dir()) {
        file.push(INDEX);
    }
    if is_file(&file).await {
        return Some(file);
    }
    let index = folder.join(INDEX);
    (is_page && is_file(&index).await).then_some(index)
}

async fn is_file(path: &Path) -> bool {
    let found = tokio::fs::metadata(path).await;
    found.is_ok_and(|found| found.is_file())
}

/// A path without `.` and `..`, so that it cannot leave the folder.
fn normal(path: &str) -> String {
    let mut names = Vec::new();
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    let end = if path.ends_with('/') && !names.is_empty() {
        "/"
    } else {
        ""
    };
    format!("/{}{end}", names.join("/"))
}

fn is_index(file: &Path) -> bool {
    file.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(INDEX))
}

/// The page itself. It tells the app where the daemon is.
async fn index(file: &Path, hint: &str, head: bool) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (
            header::CACHE_CONTROL,
            "no-store, no-cache, must-revalidate, proxy-revalidate",
        ),
        (header::PRAGMA, "no-cache"),
        (header::EXPIRES, "0"),
    ];
    if head {
        return (headers, Body::empty()).into_response();
    }
    match tokio::fs::read(file).await {
        Ok(page) => (headers, with_hint(&String::from_utf8_lossy(&page), hint)).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, headers).into_response(),
    }
}

/// Any other file, packed if the browser takes it like that.
async fn asset(file: &Path, asked: &HeaderMap, head: bool) -> Response {
    let vary = (header::VARY, "Accept-Encoding");
    let Some((packed, encoding)) = packed(file, asked).await else {
        return (StatusCode::NOT_ACCEPTABLE, [vary]).into_response();
    };
    let cache = match has_hash(file) {
        true => "public, max-age=31536000, immutable",
        false => "no-cache",
    };
    let headers = [
        vary,
        (header::CONTENT_TYPE, content_type(file)),
        (header::CACHE_CONTROL, cache),
    ];
    let body = match head {
        true => Ok(Vec::new()),
        false => tokio::fs::read(packed).await,
    };
    let mut response = match body {
        Ok(body) => (headers, body).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, headers).into_response(),
    };
    if encoding != Encoding::Plain {
        let name = HeaderValue::from_static(encoding.name());
        response
            .headers_mut()
            .insert(header::CONTENT_ENCODING, name);
    }
    response
}

/// `None` if the client refuses every form that there is.
async fn packed(file: &Path, asked: &HeaderMap) -> Option<(PathBuf, Encoding)> {
    let asked = asked.get(header::ACCEPT_ENCODING);
    let asked = asked.and_then(|asked| asked.to_str().ok());
    let accepted = match asked.filter(|asked| !asked.is_empty()) {
        Some(asked) => Encoding::accepted(asked),
        None => vec![Encoding::Plain],
    };
    for encoding in accepted {
        let mut packed = file.as_os_str().to_owned();
        packed.push(encoding.ending());
        let packed = PathBuf::from(packed);
        if encoding == Encoding::Plain || is_file(&packed).await {
            return Some((packed, encoding));
        }
    }
    None
}

/// Whether the name of a file holds a hash of what is in it, as in `index-abc123def4567890.js`.
/// Such a file never changes.
fn has_hash(file: &Path) -> bool {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let parts: Vec<_> = name.split(['-', '.']).collect();
    let is_hash =
        |part: &&str| part.len() >= 16 && part.bytes().all(|byte| byte.is_ascii_hexdigit());
    parts.len() > 2 && parts[1..parts.len() - 1].iter().any(is_hash)
}

fn content_type(file: &Path) -> &'static str {
    let ending = file.extension().unwrap_or_default().to_ascii_lowercase();
    match ending.to_str().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "map" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "eot" => "application/vnd.ms-fontobject",
        _ => "application/octet-stream",
    }
}

/// Whether a proxy says that the browser came to it over HTTPS.
fn is_secure(headers: &HeaderMap) -> bool {
    let scheme = headers.get("x-forwarded-proto");
    let scheme = scheme.and_then(|scheme| scheme.to_str().ok());
    let first = scheme.and_then(|scheme| scheme.split(',').next());
    first.is_some_and(|scheme| scheme.trim() == "https")
}

/// Tells the app how to reach this daemon, as a script.
fn hint(headers: &HeaderMap, secure: bool, label: &str) -> String {
    let host = headers.get(header::HOST);
    let host = host.and_then(|host| host.to_str().ok()).unwrap_or_default();
    // Browsers leave out the usual port, but the app needs one.
    let listen = match (host.is_empty() || has_port(host), secure) {
        (true, _) => host.to_owned(),
        (false, true) => format!("{host}:443"),
        (false, false) => format!("{host}:80"),
    };
    let hint = json!({ "listen": listen, "useTls": secure, "label": label }).to_string();
    // Nothing in it may end the script.
    let hint = hint
        .replace('<', "\\u003C")
        .replace('>', "\\u003E")
        .replace('&', "\\u0026");
    format!("<script>window.__PASEO_INITIAL_DAEMON_CONNECTION__={hint}</script>")
}

fn has_port(host: &str) -> bool {
    let port = match host.strip_prefix('[') {
        // An IPv6 address has colons of its own.
        Some(rest) => rest
            .split_once(']')
            .and_then(|(_, end)| end.strip_prefix(':')),
        None => host.split_once(':').map(|(_, port)| port),
    };
    port.is_some_and(|port| {
        (1..=5).contains(&port.len()) && port.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// Puts the script at the end of the page's head.
fn with_hint(page: &str, script: &str) -> String {
    const END: &str = "</head>";
    match page.to_ascii_lowercase().find(END) {
        Some(at) => format!("{}{script}{END}{}", &page[..at], &page[at + END.len()..]),
        None => format!("{script}{page}"),
    }
}

#[cfg(test)]
mod tests;
