//! The folders that sessions ran in. The daemon may run Windows, whatever this app runs on.

use paseo_client::directory::Workspaces;

/// A project of the daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub folder: String,
    pub name: String,
}

/// Those that the daemon told of, by their names.
pub fn projects(told: &Workspaces) -> Vec<Project> {
    let projects = told.projects().map(|said| {
        let own = said.project_custom_name.clone().flatten();
        Project {
            folder: said.project_root_path.clone(),
            name: own.unwrap_or_else(|| said.project_display_name.clone()),
        }
    });
    let mut projects: Vec<_> = projects.collect();
    projects.sort_by(|one, other| one.name.cmp(&other.name));
    projects
}

/// The name of the project that a folder is in, and where in it. A folder outside of all projects
/// is named in full.
pub fn describe(folder: &str, projects: &[Project]) -> String {
    let is_windows = is_windows(folder);
    let label = |path: &str| match is_windows {
        true => without_slash(&single_slashes(
            &normalize(path).unwrap_or_else(|| path.into()),
        )),
        false => without_slash(path),
    };
    let own = label(folder);
    let mut best: Option<(usize, &str, &str)> = None;
    for project in projects {
        if is_windows && !self::is_windows(&project.folder) {
            continue;
        }
        let root = label(&project.folder);
        let length = units(&root);
        if length == 0 || best.is_some_and(|(best, ..)| length <= best) {
            continue;
        }
        let Some((start, rest)) = split(&own, length) else {
            continue;
        };
        let is_same = match is_windows {
            true => start.to_lowercase() == root.to_lowercase(),
            false => start == root,
        };
        if is_same && (rest.is_empty() || rest.starts_with('/')) {
            best = Some((length, &project.name, rest));
        }
    }
    match best {
        None => without_slash(folder),
        Some((_, name, rest)) => match rest.strip_prefix('/') {
            None | Some("") => name.into(),
            Some(inside) => format!("{name} · {inside}"),
        },
    }
}

/// Whether two paths lead to the same folder. Windows does not tell capitals apart.
pub fn is_same(left: &str, right: &str) -> bool {
    let Some((one, other)) = normalize(left).zip(normalize(right)) else {
        return false;
    };
    if is_windows(left) || is_windows(right) {
        one.to_lowercase() == other.to_lowercase()
    } else {
        one == other
    }
}

/// As the original counts the length of a text.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `None` if it is shorter, or a character would break.
fn split(text: &str, length: usize) -> Option<(&str, &str)> {
    let mut before = 0;
    for (at, character) in text.char_indices() {
        if before >= length {
            return (before == length).then(|| text.split_at(at));
        }
        before += character.len_utf16();
    }
    (before == length).then_some((text, ""))
}

const fn is_slash(character: char) -> bool {
    matches!(character, '/' | '\\')
}

/// `C:\…`, `\\?\…` and `\\server\share`, with any slashes.
fn is_windows(path: &str) -> bool {
    if let [drive, b':', b'/' | b'\\', ..] = path.as_bytes() {
        return drive.is_ascii_alphabetic();
    }
    let mut characters = path.chars();
    if !(0..2).all(|_| characters.next().is_some_and(is_slash)) {
        return false;
    }
    let mut parts = characters.as_str().split(is_slash);
    let (server, share) = (parts.next().unwrap_or_default(), parts.next());
    match share {
        None => false,
        Some(share) => server == "?" || !server.is_empty() && !share.is_empty(),
    }
}

/// Without slashes at the end, and on Windows with `/` and a capital for the drive. `None` if it
/// says nothing.
fn normalize(path: &str) -> Option<String> {
    if path.trim().is_empty() {
        return None;
    }
    if is_windows(path) {
        let path = plain(&path.replace('\\', "/"));
        if let [drive, b':', b'/', ..] = path.as_bytes()
            && drive.is_ascii_alphabetic()
        {
            let drive = char::from(drive.to_ascii_uppercase());
            return Some(format!("{drive}:/{}", path[3..].trim_end_matches('/')));
        }
        if let Some(remote) = path.strip_prefix("//") {
            let mut parts = remote.splitn(3, '/');
            let (server, share) = (parts.next(), parts.next());
            if let Some((server, share)) = server.zip(share)
                && !server.is_empty()
                && !share.is_empty()
            {
                let rest = parts.next().unwrap_or_default().trim_end_matches('/');
                let slash = if rest.is_empty() { "" } else { "/" };
                return Some(format!("//{server}/{share}{slash}{rest}"));
            }
        }
    }
    let plain = path.trim_end_matches('/');
    Some(if plain.is_empty() { "/" } else { plain }.into())
}

/// Without the `//?/` that Windows has before long paths.
fn plain(path: &str) -> String {
    let Some(long) = path.strip_prefix("//?/") else {
        return path.into();
    };
    if matches!(long.as_bytes(), [drive, b':', b'/', ..] if drive.is_ascii_alphabetic()) {
        return long.into();
    }
    let is_remote = long
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("UNC/"));
    let mut parts = long.get(4..).unwrap_or_default().split('/');
    let has_share = parts.next().is_some_and(|server| !server.is_empty())
        && parts.next().is_some_and(|share| !share.is_empty());
    if is_remote && has_share {
        return format!("//{}", &long[4..]);
    }
    path.into()
}

fn without_slash(path: &str) -> String {
    match units(path) {
        0 | 1 => path.into(),
        _ => path.trim_end_matches('/').into(),
    }
}

/// Several slashes become one, but not those at the start.
fn single_slashes(path: &str) -> String {
    let inside = path.trim_start_matches('/');
    let start = path.len() - inside.len();
    let mut single = path[..start].to_owned();
    for character in inside.chars() {
        if character != '/' || !single.ends_with('/') || single.len() == start {
            single.push(character);
        }
    }
    single
}
