//! Oh My Pi, which this daemon cannot run yet. It is in the list, switched off, as in Paseo.

use futures_util::future::BoxFuture;
use paseo_core::agents::{About, Catalog};

use crate::providers::{Opened, Opening, Provider, ProviderError};

pub const ID: &str = "omp";

pub struct Omp;

impl Provider for Omp {
    fn about(&self) -> About {
        About {
            label: "Oh My Pi".into(),
            description: "Multi-provider coding agent with native approvals, host tools, and \
                          subagents"
                .into(),
            docs: Some("https://paseo.sh/docs/supported-providers/omp".into()),
            default_mode: Some("full".into()),
            disabled: true,
            ..About::default()
        }
    }

    fn catalog<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(false) })
    }

    fn open(&self, _: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        Box::pin(async {
            let error = "This daemon cannot run Oh My Pi yet";
            Err(ProviderError(error.into()))
        })
    }
}
