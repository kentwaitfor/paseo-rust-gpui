//! One browser tab.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Number;

use crate::address::Address;
use crate::viewport::Viewport;

/// Paseo's name for a browser tab. Agents use it too.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BrowserId(pub String);

impl fmt::Display for BrowserId {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(&self.0)
    }
}

/// Whether the pages of a workspace on another machine come through that machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Routing {
    Host,
    Local,
}

/// What is known of a tab, in the shape that Paseo keeps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Browser {
    /// Whose cookies it uses.
    #[serde(default = "default_profile", deserialize_with = "profile")]
    pub(crate) profile_slug: String,
    pub(crate) browser_id: BrowserId,
    #[serde(rename = "url")]
    pub address: Address,
    pub title: String,
    pub is_loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// Where the picture of the page is.
    #[serde(rename = "faviconUrl", deserialize_with = "Option::deserialize")]
    pub icon: Option<String>,
    #[serde(rename = "lastError", deserialize_with = "Option::deserialize")]
    pub error: Option<String>,
    #[serde(default)]
    pub viewport: Viewport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routing_mode: Option<Routing>,
    created_at: Number,
}

const DEFAULT_PROFILE: &str = "default";

fn default_profile() -> String {
    DEFAULT_PROFILE.into()
}

/// One that Paseo would not take is the default one.
fn profile<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let kept = serde_json::Value::deserialize(from)?;
    let kept = kept.as_str().filter(|slug| is_profile(slug));
    Ok(kept.unwrap_or(DEFAULT_PROFILE).into())
}

fn is_profile(slug: &str) -> bool {
    let is_part = |part: &str| {
        let of_part = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        !part.is_empty() && part.bytes().all(of_part)
    };
    slug.len() <= 48 && slug.split('-').all(is_part)
}

impl Browser {
    /// `at` is in milliseconds since 1970.
    pub fn new(id: BrowserId, address: Option<&str>, at: i64) -> Self {
        Self {
            profile_slug: default_profile(),
            browser_id: id,
            address: address.map_or_else(Address::blank, Address::meant_by),
            title: String::new(),
            is_loading: false,
            can_go_back: false,
            can_go_forward: false,
            icon: None,
            error: None,
            viewport: Viewport::Responsive,
            routing_mode: None,
            created_at: at.into(),
        }
    }

    pub fn id(&self) -> &BrowserId {
        &self.browser_id
    }

    /// What the tab is called.
    pub fn label(&self) -> String {
        match self.title.trim() {
            "" => self.address.place(),
            title => title.into(),
        }
    }

    /// Another page is there or about to come. The picture of the last one is not its own.
    pub(crate) fn goes_to(&mut self, address: Address) {
        if self.address != address {
            self.icon = None;
        }
        self.address = address;
        self.error = None;
    }

    /// As it is kept: what goes on now is over at the next start.
    pub(crate) fn at_rest(&self) -> Self {
        Self {
            is_loading: false,
            error: None,
            ..self.clone()
        }
    }
}
