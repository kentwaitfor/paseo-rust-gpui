//! The pull requests that agents watch, by their addresses alone.

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use paseo_core::remotes::{Address, HostKind, Transport};
use paseo_core::watches::Snapshot;
use url::Url;

use super::{AskedRequest, CodeHosts, Failure, Pace, Pause, Watching};
use crate::watches::{Found, Sources};

const NO_URL: &str = "Enter a supported change request URL.";

impl CodeHosts {
    fn watching(&self, forge: &str) -> Option<&dyn Watching> {
        self.kind(HostKind::named(forge)?).watching()
    }

    async fn find_request(&self, address: &str) -> Result<Found, String> {
        let address = address.trim();
        let has_spaces = address.contains(char::is_whitespace);
        let url = Url::parse(address).ok().filter(|_| !has_spaces);
        let url = url.filter(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.username().is_empty()
                && url.password().is_none_or(str::is_empty)
        });
        let url = url.ok_or(NO_URL)?;
        let host = url.host_str().unwrap_or_default();
        let host = host.trim_end_matches('.').to_lowercase();
        if host.is_empty() {
            return Err(NO_URL.into());
        }
        let server = async |host: String| {
            let address = Address {
                transport: Transport::Web,
                host,
                port: None,
                path: String::new(),
            };
            self.server_at(&address).await
        };
        let found = match url.port() {
            Some(port) => match server(format!("{host}:{port}")).await {
                Some(found) => Some(found),
                None => server(host.clone()).await,
            },
            None => server(host.clone()).await,
        };
        let kind = found.map(|server| server.kind).ok_or_else(|| {
            format!(
                "Could not recognize a supported forge for host {host}. \
                 Authenticate the forge CLI for this host first."
            )
        })?;
        let forge = kind.id();
        let watching = self
            .kind(kind)
            .watching()
            .ok_or_else(|| format!("Change request watches are not supported for {forge} yet."))?;
        Ok(Found {
            forge: forge.into(),
            url: watching.url(address)?,
        })
    }
}

impl Sources for CodeHosts {
    fn find<'a>(&'a self, address: &'a str) -> BoxFuture<'a, Result<Found, String>> {
        self.find_request(address).boxed()
    }

    fn can_watch(&self, forge: &str) -> bool {
        self.watching(forge).is_some()
    }

    fn url(&self, forge: &str, address: &str) -> Option<String> {
        self.watching(forge)?.url(address).ok()
    }

    fn describe(&self, forge: &str, url: &str) -> String {
        let watching = self.watching(forge);
        watching.map_or_else(|| url.to_owned(), |watching| watching.describe(url))
    }

    fn host(&self, forge: &str, url: &str) -> String {
        let watching = self.watching(forge);
        watching.map_or_else(String::new, |watching| watching.host(url))
    }

    fn pace(&self, forge: &str, host: &str) -> Pace {
        let watching = self.watching(forge);
        watching.map_or(Pace::Together, |watching| watching.pace(host))
    }

    fn pause(&self, forge: &str, host: &str) -> Option<Pause> {
        self.watching(forge)?.pause(host)
    }

    fn look<'a>(
        &'a self,
        forge: &'a str,
        host: &'a str,
        asked: &'a [AskedRequest],
    ) -> BoxFuture<'a, Vec<Result<Snapshot, Failure>>> {
        match self.watching(forge) {
            Some(watching) => watching.look(host, asked),
            None => std::future::ready(vec![]).boxed(),
        }
    }
}
