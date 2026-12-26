//! What the app keeps for its next start.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use gpui::{App, Global};
use serde_json::{Map, Value, json};

use crate::layout::SIDEBAR_WIDTH;

/// Keeps texts and bytes under names. Files do it on the desktop and on iOS, and the browser on the
/// web.
pub trait Storage {
    fn read(&self, name: &str) -> Option<String>;
    /// The app goes on if this fails, so whoever implements it reports that.
    fn write(&self, name: &str, text: &str);

    /// What is too large for the texts, such as a picture.
    fn read_bytes(&self, id: &str) -> Option<Vec<u8>>;
    /// As with a text, whoever implements it reports a failure.
    fn write_bytes(&self, id: &str, bytes: &[u8]);
    /// Forgets the bytes under all other IDs.
    fn keep_bytes(&self, ids: &BTreeSet<&str>);
}

/// Forgets everything when it goes away, for tests.
#[derive(Debug, Default)]
pub struct Memory {
    texts: RefCell<HashMap<String, String>>,
    bytes: RefCell<HashMap<String, Vec<u8>>>,
}

impl Storage for Memory {
    fn read(&self, name: &str) -> Option<String> {
        self.texts.borrow().get(name).cloned()
    }

    fn write(&self, name: &str, text: &str) {
        self.texts.borrow_mut().insert(name.into(), text.into());
    }

    fn read_bytes(&self, id: &str) -> Option<Vec<u8>> {
        self.bytes.borrow().get(id).cloned()
    }

    fn write_bytes(&self, id: &str, bytes: &[u8]) {
        self.bytes.borrow_mut().insert(id.into(), bytes.into());
    }

    fn keep_bytes(&self, ids: &BTreeSet<&str>) {
        self.bytes.borrow_mut().retain(|id, _| ids.contains(&**id));
    }
}

/// What the app was started with.
pub fn storage(cx: &App) -> Rc<dyn Storage> {
    Kept::of(cx)
}

pub(crate) struct Kept(pub(crate) Rc<dyn Storage>);

impl Global for Kept {}

impl Kept {
    pub(crate) fn of(cx: &App) -> Rc<dyn Storage> {
        cx.global::<Self>().0.clone()
    }
}

const PANELS: &str = "panel-state";
const PANELS_VERSION: u32 = 17;

/// What Paseo keeps about all panels together, by its names. Parts of it belong to different views,
/// so each one reads it again before it writes.
fn panel_state(storage: &dyn Storage) -> Map<String, Value> {
    let mut kept: Value = storage
        .read(PANELS)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // An older or newer Paseo may mean something else by the same names.
    let same_version = kept["version"] == PANELS_VERSION;
    match kept.get_mut("state").map(Value::take) {
        Some(Value::Object(state)) if same_version => state,
        _ => Map::new(),
    }
}

/// What is kept about the panels under this name.
pub fn read_panels(storage: &dyn Storage, name: &str) -> Option<Value> {
    panel_state(storage).remove(name)
}

/// Changes what is kept about the panels under this name, and nothing else of them.
pub fn change_panels(storage: &dyn Storage, name: &str, change: impl FnOnce(&mut Value)) {
    let mut state = panel_state(storage);
    change(state.entry(name).or_insert(Value::Null));
    let kept = json!({ "state": state, "version": PANELS_VERSION });
    storage.write(PANELS, &kept.to_string());
}

/// How the user left the sidebar, in Paseo's name and shape.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Panels {
    pub(crate) sidebar_open: bool,
    pub(crate) sidebar_width: f32,
    /// Whether an open workspace has the whole window.
    pub(crate) focus_mode: bool,
}

impl Panels {
    pub(crate) fn read(storage: &dyn Storage, open_at_first: bool) -> Self {
        let state = panel_state(storage);
        let desktop = |name: &str| state.get("desktop").and_then(|own| own[name].as_bool());
        let width = state.get("sidebarWidth").and_then(Value::as_f64);
        Self {
            sidebar_open: desktop("agentListOpen").unwrap_or(open_at_first),
            focus_mode: desktop("focusModeEnabled").unwrap_or(false),
            #[expect(clippy::cast_possible_truncation, reason = "a width on a screen")]
            sidebar_width: width.map_or(SIDEBAR_WIDTH, |width| width as f32),
        }
    }

    pub(crate) fn write(&self, storage: &dyn Storage) {
        change_panels(storage, "desktop", |desktop| {
            if !desktop.is_object() {
                *desktop = json!({});
            }
            desktop["agentListOpen"] = self.sidebar_open.into();
            desktop["focusModeEnabled"] = self.focus_mode.into();
        });
        change_panels(storage, "sidebarWidth", |width| {
            *width = self.sidebar_width.into();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_start_has_paseos_defaults() {
        let panels = Panels::read(&Memory::default(), true);
        assert_eq!((panels.sidebar_open, panels.sidebar_width), (true, 320.));
        assert!(!Panels::read(&Memory::default(), false).sidebar_open);
    }

    #[test]
    fn it_keeps_what_it_does_not_know() {
        let storage = Memory::default();
        let paseos = json!({
            "state": {
                "desktop": { "agentListOpen": false, "focusModeEnabled": true },
                "sidebarWidth": 400.5,
                "treeRailWidth": 240,
            },
            "version": 17,
        });
        storage.write(PANELS, &paseos.to_string());
        let mut panels = Panels::read(&storage, true);
        assert_eq!((panels.sidebar_open, panels.sidebar_width), (false, 400.5));
        assert!(panels.focus_mode);

        panels.sidebar_open = true;
        // Somebody else keeps something meanwhile.
        change_panels(&storage, "treeRailWidth", |width| *width = 260.into());
        panels.write(&storage);
        let kept: Value = serde_json::from_str(&storage.read(PANELS).unwrap()).unwrap();
        let mut expected = paseos;
        expected["state"]["desktop"]["agentListOpen"] = true.into();
        expected["state"]["treeRailWidth"] = 260.into();
        assert_eq!(read_panels(&storage, "treeRailWidth"), Some(260.into()));
        assert_eq!(kept, expected);
    }

    #[test]
    fn it_starts_anew_when_it_cannot_read_what_was_kept() {
        for text in [
            "",
            "{",
            "[]",
            r#"{"state":7,"version":17}"#,
            r#"{"state":{"sidebarWidth":9},"version":3}"#,
        ] {
            let storage = Memory::default();
            storage.write(PANELS, text);
            assert_eq!(Panels::read(&storage, true).sidebar_width, 320., "{text}");
        }
        let storage = Memory::default();
        storage.write(PANELS, r#"{"state":{"desktop":3},"version":17}"#);
        Panels::read(&storage, true).write(&storage);
        assert!(Panels::read(&storage, false).sidebar_open);
    }
}
