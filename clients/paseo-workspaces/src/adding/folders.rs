//! Folders of a daemon's machine that somebody can choose. It may run another system than this
//! app, so both kinds of slashes count.

const SLASHES: [char; 2] = ['/', '\\'];

/// The last part of a path.
pub(super) fn name(path: &str) -> &str {
    let path = path.trim_end_matches(SLASHES);
    path.rsplit(SLASHES).next().unwrap_or_default()
}

/// A path with `~` for the folder of its user.
pub fn short(path: &str) -> String {
    let below = ["/Users/", "/home/"]
        .iter()
        .find_map(|homes| path.strip_prefix(homes));
    match below.map(|below| below.split_at(below.find('/').unwrap_or(below.len()))) {
        Some((user, rest)) if !user.is_empty() => format!("~{rest}"),
        _ => path.to_owned(),
    }
}

/// The folder that a path is in. A root keeps its slash.
pub(super) fn parent(path: &str) -> Option<&str> {
    let path = path.trim_end_matches(SLASHES);
    if is_share(path) {
        return None;
    }
    let slash = path.rfind(SLASHES)?;
    let parent = &path[..slash];
    let is_root = parent.is_empty() || is_drive(parent) && parent.len() == 2;
    Some(if is_root { &path[..=slash] } else { parent })
}

/// `\\server\share`, which is in no folder.
fn is_share(path: &str) -> bool {
    let mut starts = path.chars();
    let is_remote = (0..2).all(|_| starts.next().is_some_and(|start| SLASHES.contains(&start)));
    let parts: Vec<_> = starts.as_str().split(SLASHES).collect();
    is_remote && parts.len() == 2 && parts.iter().all(|part| !part.is_empty())
}

/// Whether it begins with `C:`.
fn is_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [drive, b':', ..] if drive.is_ascii_alphabetic())
}

pub(super) fn join(folder: &str, name: &str) -> String {
    let slash = if folder.contains('\\') && !folder.contains('/') {
        '\\'
    } else {
        '/'
    };
    format!("{}{slash}{name}", folder.trim_end_matches(SLASHES))
}

/// Where new projects may go: beside the recent ones, or where people often keep them.
fn usual(recent: &[String]) -> impl Iterator<Item = &str> {
    const OFTEN: [&str; 6] = [
        "~/dev",
        "~/Developer",
        "~/src",
        "~/projects",
        "~/workspace",
        "~",
    ];
    recent
        .iter()
        .filter_map(|project| parent(project))
        .chain(OFTEN)
}

/// Where a new project goes unless the user says something else. `last` is where the one before went.
pub(super) fn default_location(last: Option<&str>, recent: &[String]) -> String {
    let beside = || recent.iter().find_map(|project| parent(project));
    last.or_else(beside).unwrap_or("~").to_owned()
}

/// Why a folder can't have this name.
pub(super) fn why_not(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if matches!(name, "" | "." | "..") {
        Some("Enter a folder name")
    } else if name.contains(SLASHES) {
        Some("Use a name without slashes")
    } else if is_drive(name) {
        Some("Use a name without a drive letter")
    } else {
        None
    }
}

/// A folder in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub path: String,
    /// The user typed it, and nobody has looked whether it is there.
    pub is_typed: bool,
}

/// The folders for what somebody typed: the known ones that fit, and those that the daemon found.
pub(super) fn matching<'a>(
    known: impl IntoIterator<Item = &'a str>,
    found: &'a [String],
    typed: &str,
) -> Vec<Folder> {
    let typed = typed.trim();
    let known = known.into_iter().map(str::trim);
    let known = known.filter(|path| typed.is_empty() || fits(typed, path));
    let found = found.iter().map(|path| path.trim());
    let found = found.filter(|_| !typed.is_empty());
    let mut paths = vec![];
    for path in known.chain(found) {
        if !path.is_empty() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    let is_path = typed.starts_with(['/', '~'])
        || typed.starts_with(r"\\")
        || is_drive(typed) && typed[2..].starts_with(SLASHES);
    let is_new = is_path && !paths.contains(&typed);
    let own = is_new.then(|| Folder {
        path: typed.to_owned(),
        is_typed: true,
    });
    let others = paths.into_iter().map(|path| Folder {
        path: path.to_owned(),
        is_typed: false,
    });
    own.into_iter().chain(others).collect()
}

/// The places for a new project that fit what somebody typed. The one that is chosen comes first.
pub fn locations(chosen: &str, recent: &[String], found: &[String], typed: &str) -> Vec<Folder> {
    let others = usual(recent).filter(|path| *path != chosen);
    matching(std::iter::once(chosen).chain(others), found, typed)
}

fn fits(typed: &str, path: &str) -> bool {
    let clean = |text: &str| text.trim().replace('\\', "/").to_lowercase();
    let (typed, path) = (clean(typed), clean(path));
    let letters =
        |text: &str| -> String { text.chars().filter(char::is_ascii_alphanumeric).collect() };
    let (typed_letters, path_letters) = (letters(&typed), letters(&path));
    matches!(&*typed, "~" | "~/")
        || is_in(&typed, &path)
        || !typed_letters.is_empty() && is_in(&typed_letters, &path_letters)
}

/// Whether the letters are in one word in this order, maybe with others between them. A text with
/// spaces has to be there as it is.
fn is_in(wanted: &str, text: &str) -> bool {
    text.contains(wanted)
        || text.split_whitespace().any(|word| {
            let mut letters = word.chars();
            wanted
                .chars()
                .all(|wanted| letters.any(|letter| letter == wanted))
        })
}
