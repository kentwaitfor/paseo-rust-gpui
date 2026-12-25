//! Paths in a workspace. They have `/` between their parts and begin at the workspace, which is
//! itself called `.`.

/// The workspace.
pub const ROOT: &str = ".";

/// The folder that something is in.
pub fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(end) if end > 0 => &path[..end],
        _ => ROOT,
    }
}

/// Whether it is this folder, or something in it.
pub fn is_within(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Where something is after a folder above it, or itself, got another name.
pub fn moved(path: &str, from: &str, to: &str) -> Option<String> {
    is_within(path, from).then(|| format!("{to}{}", &path[from.len()..]))
}

/// Whether it or a folder above it has a name that begins with a dot.
pub fn is_hidden(path: &str) -> bool {
    let mut parts = path.split('/');
    parts.any(|part| part != "." && part != ".." && part.starts_with('.'))
}

/// The folders on the way to a folder, from the workspace to that folder itself.
pub(crate) fn way_to(folder: &str) -> Vec<String> {
    let mut way = vec![ROOT.to_owned()];
    if folder != ROOT {
        let mut path = String::new();
        for part in folder.split('/').filter(|part| !part.is_empty()) {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(part);
            way.push(path.clone());
        }
    }
    way
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_knows_its_folders() {
        assert_eq!(parent("a/b/c"), "a/b");
        assert_eq!(parent("a"), ROOT);
        assert_eq!(way_to("a/b"), [".", "a", "a/b"]);
        assert_eq!(way_to(ROOT), ["."]);
        assert!(is_within("a/b", "a") && is_within("a", "a"));
        assert!(!is_within("ab", "a"));
        assert_eq!(moved("a/b/c", "a/b", "a/d").as_deref(), Some("a/d/c"));
        assert_eq!(moved("a/bc", "a/b", "a/d"), None);
    }

    #[test]
    fn a_dot_hides_all_below_it() {
        assert!(is_hidden(".git/config") && is_hidden("a/.b"));
        assert!(!is_hidden("./a") && !is_hidden("../a.b") && !is_hidden(ROOT));
    }
}
