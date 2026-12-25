//! The variables for a program that the app starts. Those that are only for the app itself go.

use std::collections::BTreeMap;

use crate::machine::{Machine, System};
use crate::path::normalize;

const OWN: [&str; 5] = [
    "PASEO_NODE_ENV",
    "PASEO_DESKTOP_MANAGED",
    "PASEO_SUPERVISED",
    "ELECTRON_RUN_AS_NODE",
    "ELECTRON_NO_ATTACH_CONSOLE",
];

/// An AppImage sets these for the program in it.
const OF_APP_IMAGE: [&str; 5] = [
    "APPIMAGE",
    "APPDIR",
    "ARGV0",
    "OWD",
    "APPIMAGE_LIBRARY_PATH",
];

/// An AppImage puts its own folders into these. With what else than `:` separates them.
const LISTS: [(&str, Option<char>); 4] = [
    ("PATH", None),
    ("LD_LIBRARY_PATH", Some(';')),
    ("XDG_DATA_DIRS", None),
    ("GSETTINGS_SCHEMA_DIR", None),
];

pub(crate) fn for_others(machine: &Machine<'_>) -> BTreeMap<String, String> {
    let mut variables = machine.environment.clone();
    for name in OWN {
        variables.remove(name);
    }
    if machine.system != System::Linux {
        return variables;
    }
    let desktop = variables.get("CHROME_DESKTOP").map(String::as_str);
    if let Some("Paseo.desktop" | "paseo-desktop.desktop") = desktop {
        variables.remove("CHROME_DESKTOP");
    }
    variables.remove("PASEO_DESKTOP_SANDBOX_REASON");
    let folder = machine.variable("APPDIR");
    if folder.is_none() && machine.variable("APPIMAGE").is_none() {
        return variables;
    }
    for name in OF_APP_IMAGE {
        variables.remove(name);
    }
    let folder = folder.map(|folder| normalize(folder).trim_end_matches('/').to_owned());
    let Some(folder) = folder.filter(|folder| folder.starts_with('/')) else {
        return variables;
    };
    for (name, other) in LISTS {
        let Some(list) = variables.remove(name) else {
            continue;
        };
        let parts: Vec<_> = list
            .split(|letter| letter == ':' || Some(letter) == other)
            .collect();
        let others = parts.iter().filter(|part| !is_in(part, &folder));
        let others: Vec<_> = others.copied().collect();
        let list = if others.len() == parts.len() {
            list
        } else {
            others.join(":")
        };
        if !list.is_empty() {
            variables.insert(name.into(), list);
        }
    }
    variables
}

fn is_in(path: &str, folder: &str) -> bool {
    let path = normalize(path);
    let inside = path.trim_end_matches('/').strip_prefix(folder);
    inside.is_some_and(|inside| inside.is_empty() || inside.starts_with('/'))
}
