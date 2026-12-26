//! Paths on the device of the daemon, which can also run on Windows.

/// Where a file is.
pub(crate) struct Resolved {
    pub(crate) whole: String,
    /// From the folder. `None` if it is not in it.
    pub(crate) inside: Option<String>,
}

/// `None` if nobody can tell where the file is.
pub(crate) fn resolve(path: &str, folder: &str) -> Option<Resolved> {
    let path = path.replace('\\', "/");
    let folder = absolute(&trim(folder).replace('\\', "/"))?;
    let start = match &*folder {
        folder if folder.ends_with('/') => folder.to_owned(),
        folder => format!("{folder}/"),
    };
    if path.starts_with('/') || is_on_drive(&path) {
        let whole = absolute(&path)?;
        let ignores_case = is_on_drive(&whole) || is_on_drive(&folder);
        let is_same = |a: &str, b: &str| match ignores_case {
            true => a.to_lowercase() == b.to_lowercase(),
            false => a == b,
        };
        let parts = whole.split_at_checked(start.len());
        let inside = parts.filter(|(first, inside)| is_same(first, &start) && !inside.is_empty());
        let inside = inside.map(|(_, inside)| inside.to_owned());
        return Some(Resolved { whole, inside });
    }
    if path == "~" || path.starts_with("~/") {
        return None;
    }
    let inside = inside(&path)?;
    Some(Resolved {
        whole: format!("{start}{inside}"),
        inside: Some(inside),
    })
}

/// A path in some folder. `None` for the folder itself, and for what is outside.
pub(crate) fn inside(path: &str) -> Option<String> {
    normal(path, true).filter(|path| !path.is_empty())
}

/// Without `.`, `..` and slashes that are too many. `None` if it `stays` in its folder and that one
/// doesn't.
pub(crate) fn normal(path: &str, stays: bool) -> Option<String> {
    let path = path.replace('\\', "/");
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() && stays {
                    return None;
                }
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

fn absolute(path: &str) -> Option<String> {
    let (start, rest) = if is_on_drive(path) {
        path.split_at(3)
    } else if path.trim_end_matches('/').starts_with("//") {
        ("//", path)
    } else {
        ("/", path.strip_prefix('/')?)
    };
    Some(format!("{start}{}", normal(rest, false)?)).map(|path| match &*path {
        "//" => "/".into(),
        _ => path,
    })
}

/// Such as `C:/`.
fn is_on_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'/', ..] if letter.is_ascii_alphabetic())
}

/// As JavaScript trims texts.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(|letter: char| {
        letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
    })
}
