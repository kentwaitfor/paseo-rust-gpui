//! All browser tabs, and how they are kept for the next start.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::browser::{Browser, BrowserId};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Browsers(BTreeMap<BrowserId, Browser>);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kept {
    state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct State {
    browsers_by_id: BTreeMap<BrowserId, Browser>,
}

impl Browsers {
    /// What Paseo calls it.
    pub const NAME: &str = "workspace-browser-store";

    /// Starts with nothing if any part of it is not what Paseo writes.
    pub fn read(text: Option<&str>) -> Self {
        let kept = text.and_then(|text| serde_json::from_str::<Kept>(text).ok());
        // An older version of the store is nothing, too.
        let kept = kept.filter(|kept| kept.version.unwrap_or(0) == 0);
        Self(
            kept.map(|kept| kept.state.browsers_by_id)
                .unwrap_or_default(),
        )
    }

    pub fn text(&self) -> String {
        let at_rest = |(id, browser): (&BrowserId, &Browser)| (id.clone(), browser.at_rest());
        let kept = Kept {
            state: State {
                browsers_by_id: self.0.iter().map(at_rest).collect(),
            },
            version: Some(0),
        };
        serde_json::to_string(&kept).unwrap_or_default()
    }

    pub fn get(&self, id: &BrowserId) -> Option<&Browser> {
        self.0.get(id)
    }

    pub fn all(&self) -> impl Iterator<Item = &Browser> {
        self.0.values()
    }

    pub(crate) fn has_icon(&self, address: &str) -> bool {
        self.all()
            .any(|browser| browser.icon.as_deref() == Some(address))
    }

    pub(crate) fn get_mut(&mut self, id: &BrowserId) -> Option<&mut Browser> {
        self.0.get_mut(id)
    }

    pub(crate) fn add(&mut self, browser: Browser) {
        self.0.insert(browser.id().clone(), browser);
    }

    /// Nothing loads any more.
    pub(crate) fn rest(&mut self) {
        for browser in self.0.values_mut() {
            *browser = browser.at_rest();
        }
    }

    pub(crate) fn remove(&mut self, id: &BrowserId) {
        self.0.remove(id);
    }
}
