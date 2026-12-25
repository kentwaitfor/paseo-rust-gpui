//! What Xcode opens of a workspace. It can't open a folder.

use std::io::{self, ErrorKind};

use crate::machine::{Entry, EntryKind, Machine};

pub(crate) const APP: &str = "Xcode";

pub(crate) fn can_open(workspace: &str, machine: &Machine<'_>) -> io::Result<bool> {
    match find_document(workspace, machine) {
        Ok(document) => Ok(document.is_some()),
        // Then the person can still choose another program.
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::PermissionDenied | ErrorKind::NotFound | ErrorKind::NotADirectory
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

/// A workspace of Xcode, or else a project, or else the description of a Swift package.
pub(crate) fn find_document(folder: &str, machine: &Machine<'_>) -> io::Result<Option<String>> {
    const PACKAGE: &str = "Package.swift";
    let entries = machine.disk.list(folder)?;
    let is_package = |entry: &Entry| entry.kind == EntryKind::File && entry.name == PACKAGE;
    let name = pick(&entries, folder, ".xcworkspace")
        .or_else(|| pick(&entries, folder, ".xcodeproj"))
        .or_else(|| entries.iter().any(is_package).then_some(PACKAGE));
    Ok(name.map(|name| format!("{}/{name}", folder.trim_end_matches('/'))))
}

/// The one with the name of the folder, or else the first by name.
fn pick<'a>(entries: &'a [Entry], folder: &str, ending: &str) -> Option<&'a str> {
    let fits = |entry: &&Entry| entry.kind == EntryKind::Folder && entry.name.ends_with(ending);
    let names = || entries.iter().filter(fits).map(|entry| &*entry.name);
    let folder = folder.split('/').rfind(|part| !part.is_empty());
    let wanted = format!("{}{ending}", folder.unwrap_or_default());
    names()
        .find(|name| *name == wanted)
        .or_else(|| names().min_by(|a, b| a.encode_utf16().cmp(b.encode_utf16())))
}
