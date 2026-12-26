//! The device, as far as it matters here.

use std::collections::BTreeMap;
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    MacOs,
    Linux,
}

pub struct Machine<'a> {
    pub system: System,
    /// The variables of the app's own process.
    pub environment: &'a BTreeMap<String, String>,
    /// The person's folder.
    pub home: &'a str,
    pub disk: &'a dyn Disk,
}

pub trait Disk {
    fn exists(&self, path: &str) -> bool;

    fn list(&self, folder: &str) -> io::Result<Vec<Entry>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Folder,
    /// Such as a link.
    Other,
}

impl Machine<'_> {
    /// `None` also if the variable is empty.
    pub(crate) fn variable(&self, name: &str) -> Option<&str> {
        let value = self.environment.get(name).map(String::as_str);
        value.filter(|value| !value.is_empty())
    }

    /// The first of these commands that is there, with its folder.
    pub(crate) fn find_command(&self, commands: &[String]) -> Option<String> {
        let mut folders: Vec<_> = self
            .variable("PATH")
            .unwrap_or_default()
            .split(':')
            .collect();
        folders.retain(|folder| !folder.is_empty());
        let own;
        if self.system == System::Linux {
            // Flatpak puts the commands of its programs here, and not into PATH.
            own = match self.variable("XDG_DATA_HOME") {
                Some(data) => format!("{data}/flatpak/exports/bin"),
                None => format!("{}/.local/share/flatpak/exports/bin", self.home),
            };
            folders.extend([&*own, "/var/lib/flatpak/exports/bin"]);
        }
        commands.iter().find_map(|command| {
            if command.starts_with('/') && self.disk.exists(command) {
                return Some(command.clone());
            }
            let mut places = folders.iter().map(|folder| format!("{folder}/{command}"));
            places.find(|place| self.disk.exists(place))
        })
    }

    /// Where the program with this name is on a Mac.
    pub(crate) fn find_app(&self, name: &str) -> Option<String> {
        if self.system != System::MacOs {
            return None;
        }
        let places = [
            format!("/Applications/{name}.app"),
            format!("{}/Applications/{name}.app", self.home),
            format!("/System/Applications/{name}.app"),
        ];
        places.into_iter().find(|place| self.disk.exists(place))
    }
}
