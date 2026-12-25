//! What the user can set for an agent that does not exist yet.

use paseo_core::agents::{Config, Setting};
use serde_json::{Map, Value};

use super::{AgentError, Agents, check_folder};
use crate::providers::{Opened, Opening};

impl Agents {
    /// The settings that a new agent would have, and its options. Some providers only say this
    /// once a model is chosen.
    pub async fn settings_before(
        &self,
        provider: &str,
        cwd: String,
        mut config: Config,
    ) -> Result<(Vec<Setting>, Map<String, Value>), AgentError> {
        let known = self.provider(provider)?;
        check_folder(&cwd).await?;
        let own = config.provider_options.clone().unwrap_or_default();
        known.check(&own).map_err(AgentError::BadOptions)?;
        let options = known.options(own);
        config.model = config.model.filter(|model| !model.trim().is_empty());
        if let Some(settings) = known.settings_before(&config).await? {
            return Ok((settings, options));
        }
        if config.model.is_none() {
            return Ok((vec![], options));
        }
        let opening = Opening {
            cwd,
            config,
            passing: true,
            ..Opening::default()
        };
        // Nobody listens to what this conversation says.
        let Opened {
            handle, session, ..
        } = known.open(opening).await?;
        handle.close().await;
        Ok((session.settings, options))
    }
}
