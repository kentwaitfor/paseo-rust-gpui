//! The pictures of the pages, by their addresses. They are kept, so that a tab has its own before anybody opens its page
//! again. Paseo keeps only the addresses, and lets the app load the pictures from there.

use std::collections::BTreeMap;

use crate::browsers::Browsers;

/// Each is a PNG in base64.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Icons(BTreeMap<String, String>);

impl Icons {
    pub const NAME: &str = "workspace-browser-icons";

    /// Starts with nothing if it is not what [`Self::text`] gives.
    pub fn read(text: Option<&str>) -> Self {
        let kept = text.and_then(|text| serde_json::from_str(text).ok());
        Self(kept.unwrap_or_default())
    }

    pub fn text(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_default()
    }

    pub(crate) fn get(&self, address: &str) -> Option<&str> {
        self.0.get(address).map(String::as_str)
    }

    pub(crate) fn add(&mut self, address: String, png: String) {
        self.0.insert(address, png);
    }

    /// Those that no tab has go.
    pub(crate) fn forget(&mut self, tabs: &Browsers) {
        self.0.retain(|address, _| tabs.has_icon(address));
    }
}
