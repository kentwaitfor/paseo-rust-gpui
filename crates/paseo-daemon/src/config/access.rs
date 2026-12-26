//! Who may reach the daemon: by which names, from which web pages and through which proxies.

use anyhow::Context;
use serde_json::{Map, Value, json};

use super::{HostNames, Proxies, host_names, origins, proxies};

#[derive(Debug)]
pub struct Access {
    /// What clients may call this machine.
    pub host_names: HostNames,
    /// Web pages that may use this daemon, besides its own. `*` stands for all.
    pub origins: Vec<String>,
    /// The proxies that may say how a browser reached them.
    pub proxies: Proxies,
}

impl Default for Access {
    fn default() -> Self {
        Self {
            host_names: HostNames::These(Vec::new()),
            origins: Vec::new(),
            proxies: Proxies::These(Vec::new()),
        }
    }
}

impl Access {
    /// Also returns the same as clients see it.
    pub(super) fn read(
        saved: &Value,
        variable: impl Fn(&str) -> Option<String>,
    ) -> anyhow::Result<(Self, Map<String, Value>)> {
        let added = variable("PASEO_HOSTNAMES").or_else(|| variable("PASEO_ALLOWED_HOSTS"));
        let names = host_names::chosen(added.as_deref(), saved);
        let trusted = proxies::chosen(
            variable("PASEO_TRUSTED_PROXIES").as_deref(),
            saved.pointer("/daemon/trustedProxies"),
        );
        let access = Self {
            host_names: HostNames::of(&names),
            origins: origins(saved, variable("PASEO_CORS_ORIGINS")),
            proxies: Proxies::of(&trusted).context("daemon.trustedProxies")?,
        };
        let shown = [
            ("hostnames", names),
            ("cors", json!({ "allowedOrigins": access.origins })),
            ("trustedProxies", trusted),
        ];
        let shown = shown.map(|(name, value)| (name.to_owned(), value));
        Ok((access, shown.into_iter().collect()))
    }
}
