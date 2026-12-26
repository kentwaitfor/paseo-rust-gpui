//! Which program a person wants for a project.

use serde_json::json;

use crate::path::trim;
use crate::programs::{Kind, Offer};

/// The same for all projects without an own one. Only older versions of Paseo wrote it.
const FOR_ALL: &str = "@paseo:preferred-editor";

/// Where the choice for a project is kept, in the same place as Paseo's app has it. A workspace
/// without a project has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preference {
    key: String,
}

impl Preference {
    pub fn new(host: &str, project: &str) -> Self {
        Self {
            key: format!("{FOR_ALL}:{}", json!([host, project])),
        }
    }

    /// The ID that the person chose. `kept` reads a text by its name.
    pub fn read(&self, kept: impl Fn(&str) -> Option<String>) -> Option<String> {
        let read = |key: &str| {
            let id = kept(key)?;
            Some(trim(&id).to_owned()).filter(|id| !id.is_empty())
        };
        read(&self.key).or_else(|| read(FOR_ALL))
    }

    /// The name under which to keep the ID of what the person chooses now.
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// The one of `offered` that a press on the button opens: what the person `wants`, or else the first.
pub fn chosen<'a>(offered: &[&'a str], wants: Option<&str>) -> Option<&'a str> {
    let wanted = offered.iter().find(|id| Some(**id) == wants);
    wanted.or(offered.first()).copied()
}

/// The editor that menus of folders name: what the person `wants`, or else the first.
pub fn editor<'a>(offered: &'a [Offer], wants: Option<&str>) -> Option<&'a Offer> {
    let editors = || offered.iter().filter(|offer| offer.kind == Kind::Editor);
    let wanted = editors().find(|offer| Some(offer.id) == wants);
    wanted.or_else(|| editors().next())
}

/// The program that shows files in their folders.
pub fn file_manager(offered: &[Offer]) -> Option<&Offer> {
    let mut offered = offered.iter();
    offered.find(|offer| offer.kind == Kind::FileManager)
}
