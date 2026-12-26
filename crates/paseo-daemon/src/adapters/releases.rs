//! Which release of a program is the latest one, asked at the place where the program's own updater looks.

use std::path::Path;

use hyper::header::{HeaderMap, HeaderValue, LOCATION, USER_AGENT};
use hyper::{Method, StatusCode};
use paseo_core::program_updates::{cask_of, tag_of};
use serde_json::Value;
use url::{Position, Url};

use super::opencode::http::{Api, collect};
use crate::providers::ProviderError;

/// How often an answer may lead to another place, as in Node.
const TURNS: usize = 20;

/// Where the releases are named. Tests have a place of their own.
pub struct Releases {
    homebrew: String,
    claude: String,
    codex: String,
    /// Leads to the latest release, for when GitHub answers no more questions.
    codex_page: String,
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Releases {
    pub fn usual() -> Self {
        Self {
            homebrew: "https://formulae.brew.sh/api/cask".into(),
            claude: "https://downloads.claude.ai/claude-code-releases".into(),
            codex: "https://api.github.com/repos/openai/codex/releases/latest".into(),
            codex_page: "https://github.com/openai/codex/releases/latest".into(),
        }
    }

    #[cfg(test)]
    pub fn at(place: &str) -> Self {
        Self {
            homebrew: format!("{place}/cask"),
            claude: format!("{place}/claude"),
            codex: format!("{place}/codex"),
            codex_page: format!("{place}/page/releases/latest"),
        }
    }

    /// `program` is the real path of the installed one. Homebrew can be behind the others.
    pub async fn claude(&self, program: &Path, channel: &str) -> Result<String, ProviderError> {
        if let Some(cask) = cask_of(&program.to_string_lossy()) {
            return self.cask(cask).await;
        }
        let url = format!("{}/{channel}", self.claude);
        let text = good(&url, get(&url).await?)?;
        Ok(String::from_utf8_lossy(&text).trim().into())
    }

    pub async fn codex(&self, program: &Path) -> Result<String, ProviderError> {
        if let Some(cask) = cask_of(&program.to_string_lossy()) {
            return self.cask(cask).await;
        }
        let answer = get(&self.codex).await?;
        let tag = if is_throttled(&answer) {
            self.codex_tag().await?
        } else {
            field(&self.codex, answer, "tag_name")?
        };
        Ok(tag.strip_prefix("rust-v").unwrap_or(&tag).into())
    }

    async fn cask(&self, name: &str) -> Result<String, ProviderError> {
        let mut url = parsed(&self.homebrew)?;
        if let Ok(mut path) = url.path_segments_mut() {
            path.push(&format!("{name}.json"));
        }
        field(url.as_str(), get(url.as_str()).await?, "version")
    }

    /// Reads it from where the page leads, without going there.
    async fn codex_tag(&self) -> Result<String, ProviderError> {
        let page = parsed(&self.codex_page)?;
        let answer = ask(Method::HEAD, &page).await?;
        let location = answer.headers.get(LOCATION);
        let location = location.filter(|_| answer.status == StatusCode::FOUND);
        let location = location.map(|location| String::from_utf8_lossy(location.as_bytes()));
        // Without a place it leads to itself, which is no release.
        let tag = tag_of(&page, &location.unwrap_or_default());
        tag.map_err(|error| ProviderError(error.to_string()))
    }
}

fn parsed(url: &str) -> Result<Url, ProviderError> {
    Url::parse(url).map_err(|error| ProviderError(error.to_string()))
}

/// GitHub answers only so many questions of people who have not signed in.
fn is_throttled(answer: &Answer) -> bool {
    let left = answer.headers.get("x-ratelimit-remaining");
    answer.status == StatusCode::TOO_MANY_REQUESTS
        || answer.status == StatusCode::FORBIDDEN && left.is_some_and(|left| left == "0")
}

fn good(url: &str, answer: Answer) -> Result<Vec<u8>, ProviderError> {
    match answer.status.is_success() {
        true => Ok(answer.body),
        false => {
            let status = answer.status.as_u16();
            Err(ProviderError(format!("{url} returned {status}")))
        }
    }
}

fn field(url: &str, answer: Answer, name: &str) -> Result<String, ProviderError> {
    let body: Value = serde_json::from_slice(&good(url, answer)?)
        .map_err(|error| ProviderError(error.to_string()))?;
    let value = body.get(name).and_then(Value::as_str);
    let value = value.ok_or_else(|| ProviderError(format!("{url} has no {name}")))?;
    Ok(value.into())
}

/// Goes wherever the answers lead.
async fn get(url: &str) -> Result<Answer, ProviderError> {
    let mut url = parsed(url)?;
    for _ in 0..=TURNS {
        let answer = ask(Method::GET, &url).await?;
        let location = answer.headers.get(LOCATION);
        let Some(location) = location.filter(|_| leads_on(answer.status)) else {
            return Ok(answer);
        };
        let next = url.join(&String::from_utf8_lossy(location.as_bytes()));
        url = next.map_err(|error| failed(&url, &error.to_string()))?;
    }
    Err(failed(&url, "it leads on and on"))
}

fn leads_on(status: StatusCode) -> bool {
    matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
}

async fn ask(method: Method, url: &Url) -> Result<Answer, ProviderError> {
    let api = Api::at(url)?;
    let headers = HeaderMap::from_iter([(USER_AGENT, HeaderValue::from_static("paseo"))]);
    // The address without what `Api` has already.
    let base = url.path().trim_end_matches('/').len();
    let rest = &url[Position::BeforePath..Position::AfterQuery][base..];
    let sent = api.send(method, rest, &[], None, Some(headers)).await;
    let (response, connection) = sent.map_err(|error| failed(url, &error.to_string()))?;
    let (parts, body) = response.into_parts();
    let body = collect(body).await;
    drop(connection);
    Ok(Answer {
        status: parts.status,
        headers: parts.headers,
        body: body.map_err(|error| failed(url, &error.to_string()))?,
    })
}

/// People see the same words as in Paseo, which do not say why.
fn failed(url: &Url, why: &str) -> ProviderError {
    tracing::warn!(%url, why, "cannot ask for the latest release");
    ProviderError("fetch failed".into())
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::http::HeaderMap;
    use axum::response::{IntoResponse, Redirect};
    use axum::routing::{get, head};
    use serde_json::json;

    use super::*;

    const PLAIN: &str = "/usr/bin/program";

    /// Says where it is.
    async fn serve(router: Router) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0));
        let listener = listener.await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        format!("http://{address}")
    }

    fn message<T>(result: Result<T, ProviderError>) -> String {
        result.err().unwrap().to_string()
    }

    #[tokio::test]
    async fn asks_the_channel_of_claude() {
        let named = async |headers: HeaderMap| {
            assert_eq!(headers["user-agent"], "paseo");
            "2.1.9\n"
        };
        let router = Router::new()
            .route("/claude/stable", get(named))
            .route("/claude/latest", get(Redirect::temporary("/new/?a=b")))
            .route("/new/", get(async || "2.2.0"))
            .route("/claude/rc", get(Redirect::to("/claude/rc")));
        let place = serve(router).await;
        let releases = Releases::at(&place);
        let ask = async |channel| releases.claude(Path::new(PLAIN), channel).await;
        assert_eq!(ask("stable").await.unwrap(), "2.1.9");
        assert_eq!(ask("latest").await.unwrap(), "2.2.0");
        assert_eq!(message(ask("rc").await), "fetch failed");
        let missing = format!("{place}/claude/none returned 404");
        assert_eq!(message(ask("none").await), missing);
    }

    #[tokio::test]
    async fn asks_homebrew_about_what_it_installed() {
        let router = Router::new()
            .route(
                "/cask/codex.json",
                get(json!({ "version": "1.2.3" }).to_string()),
            )
            .route("/cask/claude-code.json", get("{}"));
        let place = serve(router).await;
        let releases = Releases::at(&place);
        let codex = Path::new("/opt/Caskroom/codex/1.0.0/codex");
        assert_eq!(releases.codex(codex).await.unwrap(), "1.2.3");
        let claude = Path::new("/opt/Caskroom/claude-code/1.0.0/claude");
        let without = format!("{place}/cask/claude-code.json has no version");
        assert_eq!(message(releases.claude(claude, "latest").await), without);
    }

    #[tokio::test]
    async fn asks_github_about_codex() {
        let tag = json!({ "tag_name": "rust-v0.5.1" }).to_string();
        let place = serve(Router::new().route("/codex", get(tag))).await;
        let latest = Releases::at(&place).codex(Path::new(PLAIN)).await;
        assert_eq!(latest.unwrap(), "0.5.1");
        let nobody = Releases::at("http://127.0.0.1:1");
        assert_eq!(
            message(nobody.codex(Path::new(PLAIN)).await),
            "fetch failed"
        );
    }

    #[tokio::test]
    async fn reads_the_tag_from_the_page_when_github_is_asked_too_often() {
        let found = |location: &'static str| {
            let answer = (StatusCode::FOUND, [("location", location)]);
            head(async move || answer.into_response())
        };
        let busy = |status, left| get(async move || (status, [("x-ratelimit-remaining", left)]));
        let page = "/page/releases/latest";
        let ask = async |codex, page_answer| {
            let router = Router::new().route("/codex", codex);
            let place = serve(router.route(page, page_answer)).await;
            let latest = Releases::at(&place).codex(Path::new(PLAIN)).await;
            latest.map_err(|error| error.to_string().replace(&place, ""))
        };
        let tag = "/page/releases/tag/rust-v0.6.0";
        let limited = busy(StatusCode::FORBIDDEN, "0");
        assert_eq!(ask(limited, found(tag)).await.unwrap(), "0.6.0");
        let limited = busy(StatusCode::TOO_MANY_REQUESTS, "5");
        assert_eq!(ask(limited.clone(), found(tag)).await.unwrap(), "0.6.0");
        assert_eq!(
            ask(limited.clone(), found("/sign-in")).await.unwrap_err(),
            "/page/releases/latest did not redirect to a release tag"
        );
        assert_eq!(
            ask(limited, head(async || "")).await.unwrap_err(),
            "/page/releases/latest did not redirect to a release tag"
        );
        let forbidden = busy(StatusCode::FORBIDDEN, "5");
        assert_eq!(
            ask(forbidden, found(tag)).await.unwrap_err(),
            "/codex returned 403"
        );
    }
}
