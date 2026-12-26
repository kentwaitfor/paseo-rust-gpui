use axum::body::to_bytes;
use axum::http::HeaderName;

use super::*;
use crate::adapters::files::TestFolder;
use crate::config::Proxies;

const PAGE: &str = "<!DOCTYPE html><html><head></head><body>app</body></html>";
const SCRIPT: &str = "/_expo/static/js/web/index-abc123def4567890.js";

struct Answer {
    status: u16,
    headers: HeaderMap,
    body: String,
}

impl Answer {
    fn header(&self, name: HeaderName) -> &str {
        let value = self.headers.get(name);
        value.map_or("", |value| value.to_str().unwrap())
    }
}

/// A small web app, next to a file that nobody may read.
struct Test {
    app: WebApp,
    access: Access,
    _folder: TestFolder,
}

impl Test {
    fn new() -> Self {
        let folder = TestFolder::new();
        let app = folder.0.join("app");
        std::fs::create_dir_all(app.join("_expo/static/js/web")).unwrap();
        std::fs::create_dir_all(app.join(".well-known")).unwrap();
        for (path, text) in [
            ("index.html", PAGE),
            ("styles.css", "body {}"),
            (".well-known/here.json", "{}"),
            (&SCRIPT[1..], "plain"),
            (&format!("{}.br", &SCRIPT[1..]), "brotli"),
            (&format!("{}.gz", &SCRIPT[1..]), "gzip"),
            ("../secret", "secret"),
        ] {
            std::fs::write(app.join(path), text).unwrap();
        }
        Self {
            app: WebApp { folder: Some(app) },
            access: Access {
                proxies: Proxies::All,
                ..Access::default()
            },
            _folder: folder,
        }
    }

    async fn ask(&self, method: Method, path: &str, headers: &[(HeaderName, &str)]) -> Answer {
        let mut request = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            request = request.header(name, *value);
        }
        let request = request.body(Body::empty()).unwrap();
        let (parts, body) = answer(&self.app, &self.access, "label", &request.into_parts().0)
            .await
            .into_parts();
        let body = to_bytes(body, usize::MAX).await.unwrap();
        Answer {
            status: parts.status.as_u16(),
            headers: parts.headers,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }

    async fn get(&self, path: &str) -> Answer {
        self.ask(Method::GET, path, &[(header::HOST, "localhost:6869")])
            .await
    }

    async fn script(&self, accepted: &str) -> Answer {
        self.ask(Method::GET, SCRIPT, &[(header::ACCEPT_ENCODING, accepted)])
            .await
    }
}

fn hinted(listen: &str, secure: bool) -> String {
    let hint = format!(r#"{{"listen":"{listen}","useTls":{secure},"label":"label"}}"#);
    let script = format!("<script>window.__PASEO_INITIAL_DAEMON_CONNECTION__={hint}</script>");
    PAGE.replace("</head>", &format!("{script}</head>"))
}

#[tokio::test]
async fn nothing_is_served_without_the_app() {
    let mut test = Test::new();
    test.app.folder = Some("/nowhere".into());
    assert_eq!(test.get("/").await.status, 404);
    test.app.folder = None;
    assert_eq!(test.get("/").await.status, 404);
}

#[tokio::test]
async fn every_page_is_the_index_with_the_address_of_the_daemon() {
    let test = Test::new();
    for path in [
        "/",
        "/index.html",
        "/h/server/agent/1",
        "/_expo",
        "/styles.css/",
    ] {
        let page = test.get(path).await;
        assert_eq!(page.status, 200, "{path}");
        assert_eq!(page.body, hinted("localhost:6869", false), "{path}");
        assert_eq!(
            page.header(header::CONTENT_TYPE),
            "text/html; charset=utf-8"
        );
        assert!(page.header(header::CACHE_CONTROL).starts_with("no-store"));
        assert_eq!(page.header(header::VARY), "");
    }
}

#[tokio::test]
async fn the_address_always_names_a_port() {
    let test = Test::new();
    let secure = HeaderName::from_static("x-forwarded-proto");
    for (host, scheme, listen) in [
        ("paseo.example", "http", "paseo.example:80"),
        ("paseo.example", "https, http", "paseo.example:443"),
        ("[::1]", "https", "[::1]:443"),
        ("[::1]:8443", "https", "[::1]:8443"),
    ] {
        let headers = [(header::HOST, host), (secure.clone(), scheme)];
        let page = test.ask(Method::GET, "/", &headers).await;
        assert_eq!(page.body, hinted(listen, scheme.starts_with("https")));
    }
}

#[tokio::test]
async fn only_a_trusted_proxy_can_say_that_the_browser_used_https() {
    let mut test = Test::new();
    test.access.proxies = Proxies::These(Vec::new());
    let secure = HeaderName::from_static("x-forwarded-proto");
    let headers = [(header::HOST, "a.example"), (secure, "https")];
    let page = test.ask(Method::GET, "/", &headers).await;
    assert_eq!(page.body, hinted("a.example:80", false));
}

#[test]
fn a_host_name_cannot_end_the_script() {
    let mut headers = HeaderMap::new();
    let host = HeaderValue::from_static("a</script><b>&:1");
    headers.insert(header::HOST, host);
    let script = hint(&headers, false, "<i>");
    assert_eq!(script.matches('<').count(), 2);
    assert!(script.contains(r"a\u003C/script\u003E\u003Cb\u003E\u0026:1"));
    assert_eq!(with_hint("app", "<s>"), "<s>app");
    assert_eq!(with_hint("<HEAD></HEAD>é", "<s>"), "<HEAD><s></head>é");
}

#[tokio::test]
async fn a_missing_description_for_programs_is_no_page() {
    let test = Test::new();
    for path in ["/.well-known", "/.well-known/oauth-protected-resource"] {
        let missing = test.get(path).await;
        assert_eq!(missing.status, 404, "{path}");
        assert_eq!(missing.body, r#"{"error":"Not found"}"#);
    }
    assert_eq!(test.get("/.well-known/here.json").await.body, "{}");
}

#[tokio::test]
async fn files_come_in_the_form_that_the_browser_takes() {
    let test = Test::new();
    for (accepted, encoding, body) in [
        ("gzip, deflate, br", "br", "brotli"),
        ("gzip", "gzip", "gzip"),
        ("br;q=0.1, gzip;q=0.9", "gzip", "gzip"),
        ("deflate", "", "plain"),
    ] {
        let script = test.script(accepted).await;
        assert_eq!(script.header(header::CONTENT_ENCODING), encoding);
        assert_eq!(script.body, body, "{accepted}");
        assert_eq!(script.header(header::VARY), "Accept-Encoding");
        let kind = "application/javascript; charset=utf-8";
        assert_eq!(script.header(header::CONTENT_TYPE), kind);
    }
    assert_eq!(test.script("*;q=0").await.status, 406);

    let folder = test.app.folder.as_ref().unwrap();
    std::fs::remove_file(folder.join(format!("{}.br", &SCRIPT[1..]))).unwrap();
    assert_eq!(test.script("gzip, br").await.body, "gzip");
}

#[tokio::test]
async fn only_files_with_a_hash_in_their_name_are_kept_by_browsers() {
    let test = Test::new();
    let script = test.get(SCRIPT).await;
    let forever = "public, max-age=31536000, immutable";
    assert_eq!(script.header(header::CACHE_CONTROL), forever);
    let styles = test.get("/styles.css").await;
    assert_eq!(styles.body, "body {}");
    assert_eq!(styles.header(header::CACHE_CONTROL), "no-cache");
}

#[tokio::test]
async fn other_methods_and_the_daemons_own_paths_are_left_alone() {
    let test = Test::new();
    for path in [
        "/api",
        "/api/no",
        "/mcp",
        "/mcp/a",
        "/_internal/x",
        "/public/a.txt",
    ] {
        assert!(!is_for(&Method::GET, path), "{path}");
        assert_eq!(test.get(path).await.status, 404, "{path}");
    }
    assert!(is_for(&Method::GET, "/apis"));
    assert_eq!(test.ask(Method::POST, "/", &[]).await.status, 404);
    let head = test.ask(Method::HEAD, SCRIPT, &[]).await;
    assert_eq!((head.status, &*head.body), (200, ""));
}

#[tokio::test]
async fn no_path_leaves_the_folder() {
    let test = Test::new();
    for path in [
        "/../secret",
        "/_expo/../../secret",
        "/..%2fsecret",
        "//../secret",
    ] {
        assert!(!test.get(path).await.body.contains("secret"), "{path}");
    }
    assert_eq!(normal("/a/./b/../c/"), "/a/c/");
    assert_eq!(normal("/a/.."), "/");
}
