//! Where the pictures of a text are.

use super::file::{is_absolute, is_in_home, starts_with_drive, unescape};
use crate::characters::trim;

/// Where to get a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PicturePlace {
    /// It can be loaded from there, or is there itself.
    Address(String),
    /// A file, as the daemon is asked for it.
    File { folder: String, path: String },
}

/// Finds a picture of a text. Its address may be relative to the file with the text, or to the workspace if there is
/// no file.
pub fn picture_place(
    source: &str,
    file: Option<&str>,
    workspace: Option<&str>,
) -> Option<PicturePlace> {
    let source = trim(source);
    if source.is_empty() {
        return None;
    }
    if is_address(source) {
        return Some(PicturePlace::Address(source.to_owned()));
    }
    let workspace = workspace.map(trim).filter(|path| !path.is_empty());
    let path = path_near(source, file, workspace)?;
    let path = trim(&path);
    if is_address(path) {
        return Some(PicturePlace::Address(path.to_owned()));
    }
    let path = local_path(path, workspace)?;
    if let Some(shared) = Shared::parse(&path) {
        let workspace = workspace?;
        let within = extended(workspace)
            .and_then(shared_after)
            .and_then(|_| shared.within(workspace));
        return Some(PicturePlace::File {
            folder: workspace.to_owned(),
            path: within.unwrap_or(path),
        });
    }
    let path = trim(&path).to_owned();
    Some(PicturePlace::File {
        folder: folder_for(&path, workspace)?,
        path,
    })
}

fn is_address(source: &str) -> bool {
    ["http:", "https:", "data:", "blob:"]
        .iter()
        .any(|scheme| starts_with(source, scheme))
}

fn starts_with(text: &str, start: &str) -> bool {
    text.get(..start.len())
        .is_some_and(|text| text.eq_ignore_ascii_case(start))
}

/// The path of a picture that is absolute if the folder it starts from is known.
fn path_near(source: &str, file: Option<&str>, workspace: Option<&str>) -> Option<String> {
    let source = without_query(source);
    let path = if starts_with(source, "file:") {
        local_path(source, workspace)?
    } else {
        local_path(&unescape(source), workspace)?
    };
    if is_in_home(&path) || is_absolute(&path) {
        return Some(path);
    }
    let Some(folder) = file.and_then(|file| folder_of(file, workspace)) else {
        return Some(path);
    };
    let joined = joined(&folder, &path)?;
    match Shared::parse(&joined) {
        Some(shared) if !shared.is_within(workspace) => None,
        _ => Some(joined),
    }
}

/// Takes away what follows a `?` or `#`, but not the start of a long path of Windows, `\\?\`.
fn without_query(source: &str) -> &str {
    let start = extended(source).map_or(0, |rest| source.len() - rest.len());
    let end = source[start..].find(['?', '#']);
    end.map_or(source, |end| &source[..start + end])
}

fn is_slash(c: char) -> bool {
    matches!(c, '/' | '\\')
}

/// What is after the start of a long path of Windows, `\\?\`.
fn extended(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(is_slash)?.strip_prefix(is_slash)?;
    rest.strip_prefix('?')?.strip_prefix(is_slash)
}

/// What is after the `UNC\` of a long path to a shared folder.
fn shared_after(path: &str) -> Option<&str> {
    starts_with(path, "UNC").then(|| path[3..].strip_prefix(is_slash))?
}

/// Reads the path or `file:` address of a picture. Other computers are asked only for what is in the workspace.
fn local_path(source: &str, workspace: Option<&str>) -> Option<String> {
    let source = trim(source);
    if source.is_empty() {
        return None;
    }
    let shared = |path: &str| {
        let shared = Shared::parse(path)?;
        shared.is_within(workspace).then(|| shared.path())
    };
    if starts_with(source, "file:") {
        let path = without_query(source)[5..].strip_prefix("//")?;
        let names_host = !path.starts_with('/');
        let path = unescape(path);
        if names_host {
            return shared(&format!("//{path}"));
        }
        return match &path[1..] {
            rest if rest.starts_with('\\') => shared(rest),
            rest if rest.starts_with('/') => shared(&path),
            rest if starts_with_drive(rest) => Some(rest.replace('\\', "/")),
            _ => Some(path),
        };
    }
    if let Some(path) = extended(source).filter(|path| starts_with_drive(path)) {
        return Some(path.replace('\\', "/"));
    }
    if source.starts_with(is_slash) && source[1..].starts_with(is_slash) {
        return shared(source);
    }
    if starts_with_drive(source) {
        return Some(source.replace('\\', "/"));
    }
    let has_escaped_drive = matches!(source.as_bytes(), [letter, b':', b'%', rest @ ..]
        if letter.is_ascii_alphabetic() && (starts_with_code(rest, b"5c") || starts_with_code(rest, b"2f")));
    if has_escaped_drive {
        let path = unescape(source);
        if path != source {
            return local_path(&path.replace('\\', "/"), workspace);
        }
    }
    Some(source.to_owned())
}

fn starts_with_code(text: &[u8], code: &[u8]) -> bool {
    text.get(..code.len())
        .is_some_and(|text| text.eq_ignore_ascii_case(code))
}

/// A path to a folder that another computer shares, such as `\\host\share\a.png`.
struct Shared<'a> {
    host: &'a str,
    share: &'a str,
    parts: Vec<&'a str>,
}

impl<'a> Shared<'a> {
    fn parse(path: &'a str) -> Option<Self> {
        let long = extended(path);
        if long.is_some_and(starts_with_drive) {
            return None;
        }
        let after = |path: &'a str| {
            let (host, rest) = path.split_once(is_slash)?;
            let (share, rest) = rest.split_once(is_slash).unwrap_or((rest, ""));
            (!host.is_empty() && !share.is_empty()).then_some((host, share, rest))
        };
        let short = || path.strip_prefix(is_slash)?.strip_prefix(is_slash);
        let (host, share, rest) = long
            .and_then(shared_after)
            .and_then(after)
            .or_else(|| after(short()?))?;
        if matches!(host, "." | "?") {
            return None;
        }
        let mut parts = Vec::new();
        for part in rest.split(is_slash) {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop()?;
                }
                part => parts.push(part),
            }
        }
        Some(Self { host, share, parts })
    }

    fn path(&self) -> String {
        let parts: String = self.parts.iter().map(|part| format!("\\{part}")).collect();
        format!("\\\\{}\\{}{parts}", self.host, self.share)
    }

    fn is_within(&self, workspace: Option<&str>) -> bool {
        workspace.is_some_and(|workspace| self.within(workspace).is_some())
    }

    /// Its path from a folder that it is in.
    fn within(&self, folder: &str) -> Option<String> {
        let folder = Shared::parse(folder)?;
        let is_same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let is_within = is_same(self.host, folder.host)
            && is_same(self.share, folder.share)
            && self.parts.len() >= folder.parts.len()
            && self
                .parts
                .iter()
                .zip(&folder.parts)
                .all(|(a, b)| is_same(a, b));
        is_within.then(|| match &self.parts[folder.parts.len()..] {
            [] => ".".to_owned(),
            rest => rest.join("/"),
        })
    }
}

fn is_only_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':'] | [letter, b':', b'/' | b'\\'] if letter.is_ascii_alphabetic())
}

/// Makes slashes of backslashes and takes away those at the end.
fn trimmed(path: &str) -> String {
    let path = path.replace('\\', "/");
    if path == "/" || is_only_drive(&path) {
        return path;
    }
    path.trim_end_matches('/').to_owned()
}

pub(super) fn without_dots(path: &str) -> String {
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

pub(super) fn absolute(path: &str) -> Option<String> {
    let path = trimmed(path);
    if is_in_home(&path) {
        return Some(format!(
            "~/{}",
            without_dots(path.get(2..).unwrap_or_default())
        ));
    }
    if !is_absolute(&path) {
        return None;
    }
    let (start, rest) = if starts_with_drive(&path) {
        path.split_at(3)
    } else if path.starts_with("//") {
        ("//", path.trim_start_matches('/'))
    } else {
        ("/", path.as_str())
    };
    Some(trimmed(&format!("{start}{}", without_dots(rest))))
}

fn joined(folder: &str, path: &str) -> Option<String> {
    let folder = trimmed(folder);
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches('/');
    (!folder.is_empty())
        .then(|| absolute(&format!("{folder}/{path}")))
        .flatten()
}

/// The folder of the file with the text.
fn folder_of(file: &str, workspace: Option<&str>) -> Option<String> {
    let file = trim(file).replace('\\', "/");
    if file.is_empty() {
        return None;
    }
    let file = if is_absolute(&file) || is_in_home(&file) {
        absolute(&file)?
    } else {
        joined(workspace.filter(|path| is_absolute(path))?, &file)?
    };
    let file = trimmed(&file);
    if file == "/" || is_only_drive(&file) {
        return Some(if file.ends_with('/') {
            file
        } else {
            file + "/"
        });
    }
    Some(match file.rfind('/')? {
        0 => "/".to_owned(),
        end if is_only_drive(&file[..end]) => file[..=end].to_owned(),
        end => file[..end].to_owned(),
    })
}

/// The folder that the daemon looks in: the workspace, or else the whole disk.
fn folder_for(path: &str, workspace: Option<&str>) -> Option<String> {
    if is_in_home(path) {
        return Some("~".to_owned());
    }
    let workspace = workspace.filter(|workspace| is_absolute(workspace));
    if !is_absolute(path) {
        return workspace.map(str::to_owned);
    }
    if let Some(workspace) = workspace.filter(|workspace| is_in(path, workspace)) {
        return Some(workspace.to_owned());
    }
    if path.starts_with('/') {
        return Some("/".to_owned());
    }
    starts_with_drive(path).then(|| format!("{}/", &path[..2]))
}

fn is_in(path: &str, folder: &str) -> bool {
    let comparable = |path: &str| {
        let mut path = trimmed(path);
        if starts_with_drive(&path) {
            path[..1].make_ascii_uppercase();
        }
        path
    };
    let (path, folder) = (comparable(path), comparable(folder));
    let rest = path.strip_prefix(&folder);
    !folder.is_empty()
        && rest.is_some_and(|rest| rest.is_empty() || folder == "/" || rest.starts_with('/'))
}
