//! Connects conversations with Paseo's plugin in OpenCode.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use hyper::Method;
use serde_json::{Map, Value, json};
use tokio::time::timeout;

use super::bridge::{Bound, Bridge, Scope, Tools};
use super::http::{Api, Failure};
use super::{catalog, wire};
use crate::providers::ProviderError;

const UNBIND_LIMIT: Duration = Duration::from_secs(2);

/// One server and the daemon's side of its plugin.
pub struct Link {
    pub api: Api,
    pub bridge: Arc<Bridge>,
    /// Our address as the server sees it, if it is not the usual one.
    pub advertised: Option<String>,
    /// Where the plugin is, for a server that is not ours.
    pub plugin: Option<PathBuf>,
}

impl Link {
    async fn call(&self, method: &str, cwd: &str, input: &Value) -> Result<Value, ProviderError> {
        let path = format!("/api/rpc/paseo.bridge/{method}");
        let query = [(catalog::FOLDER, cwd)];
        let body = json!({ "input": input });
        let mut answer: Value = self.api.post_about(&path, &query, &body).await?;
        Ok(answer["output"].take())
    }

    /// Makes a running server read the user's sign-ins and settings again.
    pub async fn refresh(&self, cwd: &str) -> Result<(), ProviderError> {
        catalog::plugin_ready(&self.api, cwd).await?;
        self.call("refresh", cwd, &json!({})).await.map(drop)
    }
}

/// A conversation that the plugin knows.
pub struct Binding {
    link: Arc<Link>,
    session: String,
    cwd: String,
    pub tools: Arc<Tools>,
    pub environment: Map<String, Value>,
    _bound: Bound,
}

impl Binding {
    pub fn new(
        link: Arc<Link>,
        session: &str,
        cwd: &str,
        tools: Arc<Tools>,
        environment: Map<String, Value>,
    ) -> Result<Self, ProviderError> {
        let scope = Scope {
            tools: Arc::clone(&tools),
            api: link.api.clone(),
            environment: environment.clone(),
        };
        let bound = link.bridge.bind(session, scope)?;
        Ok(Self {
            link,
            session: session.into(),
            cwd: cwd.into(),
            tools,
            environment,
            _bound: bound,
        })
    }

    fn connection(&self) -> Value {
        let advertised = self.link.advertised.as_deref();
        self.link.bridge.connection(&self.session, advertised)
    }

    /// Tells the plugin about the conversation. It may have forgotten, so this is done often.
    pub async fn renew(&self) -> Result<(), ProviderError> {
        let plugin = self.link.plugin.as_ref();
        let bind = async {
            catalog::plugin_ready(&self.link.api, &self.cwd).await?;
            self.link.call("bind", &self.cwd, &self.connection()).await
        };
        let answer = bind.await.map_err(|error| {
            let place = plugin.map(|plugin| plugin.display().to_string());
            ProviderError(format!(
                "Cannot connect the Paseo tool bridge to OpenCode. Install the plugin from {} and \
                 configure a reachable bridge URL: {error}",
                place.as_deref().unwrap_or("Paseo's runtime directory")
            ))
        })?;
        if let Some(error) = answer.get("error") {
            let error = error
                .as_str()
                .map_or_else(|| error.to_string(), str::to_owned);
            return Err(ProviderError(error));
        }
        if self.tools.has_servers() && answer["features"]["mcpTools"] != true {
            let install = plugin.map(|plugin| {
                format!(
                    ", install the Paseo plugin from {}, and restart the server",
                    plugin.display()
                )
            });
            return Err(ProviderError(format!(
                "This OpenCode server cannot run the agent's MCP servers. Update OpenCode to \
                 2.0.29 or newer{}.",
                install.unwrap_or_default()
            )));
        }
        Ok(())
    }

    /// Gives the server the agent's variables, which it forgets when it ends.
    pub async fn equip(&self) -> Result<(), ProviderError> {
        Ok(self.equip_other(&self.session).await?)
    }

    /// The same for the conversation of a helper.
    pub async fn equip_other(&self, session: &str) -> Result<(), Failure> {
        let path = format!("/api/session/{session}/environment");
        let variables = json!({ "variables": self.environment });
        self.link.api.tell(Method::PUT, &path, &variables).await
    }

    /// The conversation is over for the daemon.
    pub async fn end(&self) {
        let connection = self.connection();
        let told = timeout(
            UNBIND_LIMIT,
            self.link.call("unbind", &self.cwd, &connection),
        );
        match told.await {
            Ok(Ok(_)) => {}
            Ok(Err(error)) => tracing::debug!(%error, "OpenCode still knows a conversation"),
            Err(_) => tracing::debug!("OpenCode did not say that it forgot a conversation"),
        }
        self.tools.close().await;
    }
}

/// Whether a server reads its settings from this folder.
pub async fn reads_from(
    api: &Api,
    home: &str,
    folder: &std::path::Path,
) -> Result<bool, ProviderError> {
    let entries: Vec<wire::ConfigEntry> =
        api.get("/api/config", &[(catalog::FOLDER, home)]).await?;
    let is_it = |entry: &wire::ConfigEntry| {
        entry.kind == "directory" && entry.path.as_deref().is_some_and(|path| path == folder)
    };
    Ok(entries.iter().any(is_it))
}
