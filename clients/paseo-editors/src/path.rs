//! Paths as Node handles them on macOS and Linux.

/// Without `.`, `..` and slashes that are too many. A slash at the end stays.
pub(crate) fn normalize(path: &str) -> String {
    let is_absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                parts.pop();
            }
            ".." if is_absolute => {}
            part => parts.push(part),
        }
    }
    let start = if is_absolute { "/" } else { "" };
    let end = if path.ends_with('/') && !parts.is_empty() {
        "/"
    } else {
        ""
    };
    match format!("{start}{}{end}", parts.join("/")) {
        empty if empty.is_empty() => ".".into(),
        path => path,
    }
}

/// Replaces a `~` at the start, which replies of an agent have.
pub(crate) fn expand_home(path: &str, home: &str) -> String {
    if path == "~" {
        return home.into();
    }
    let inside = path.strip_prefix("~/").or(path.strip_prefix("~\\"));
    match inside {
        Some("") => normalize(home),
        Some(inside) => normalize(&format!("{home}/{inside}")),
        None => path.into(),
    }
}

/// As JavaScript trims texts.
pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(|letter: char| {
        letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
    })
}
