//! The name of a folder, whichever way somebody writes it.

/// A path without the differences that do not matter: a slash at the end, and on Windows also the
/// kind of slash, the case of the drive, and the prefix for long paths.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Folder(String);

impl Folder {
    pub fn new(path: &str) -> Self {
        if path.trim().is_empty() {
            return Self(path.into());
        }
        Self(windows(path).unwrap_or_else(|| without_end(path).unwrap_or("/").into()))
    }

    pub fn is_nowhere(&self) -> bool {
        self.0.is_empty()
    }
}

/// `None` if nothing but slashes is there.
fn without_end(path: &str) -> Option<&str> {
    Some(path.trim_end_matches('/')).filter(|path| !path.is_empty())
}

/// `None` if it is no path of Windows.
fn windows(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    if let Some(rest) = drive(&path) {
        return Some(rest);
    }
    let rest = path.strip_prefix("//")?;
    if let Some(long) = rest.strip_prefix("?/") {
        if let Some(rest) = drive(long) {
            return Some(rest);
        }
        let prefix = long
            .get(..4)
            .filter(|start| start.eq_ignore_ascii_case("UNC/"));
        if let Some(prefix) = prefix {
            return share(&long[prefix.len()..]);
        }
    }
    share(rest)
}

fn drive(path: &str) -> Option<String> {
    let (letter, rest) = path.split_once(":/")?;
    let mut letters = letter.chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    if letters.next().is_some() {
        return None;
    }
    let rest = without_end(rest).unwrap_or_default();
    Some(format!("{}:/{rest}", letter.to_ascii_uppercase()))
}

/// A folder on another machine.
fn share(path: &str) -> Option<String> {
    let mut parts = path.splitn(3, '/').filter(|part| !part.is_empty());
    let (host, name) = (parts.next()?, parts.next()?);
    let rest = parts.next().and_then(without_end);
    let rest = rest.map(|rest| format!("/{rest}")).unwrap_or_default();
    Some(format!("//{host}/{name}{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_folder_has_one_name() {
        for (written, name) in [
            ("/repo", "/repo"),
            ("/repo//", "/repo"),
            ("/", "/"),
            ("///", "/"),
            ("repo/", "repo"),
            ("", ""),
            ("c:\\repo\\", "C:/repo"),
            ("C:/", "C:/"),
            ("\\\\?\\c:\\repo", "C:/repo"),
            ("\\\\host\\share\\repo\\", "//host/share/repo"),
            ("\\\\?\\UNC\\host\\share", "//host/share"),
            ("//host/share/", "//host/share"),
            ("/a\\b", "/a\\b"),
        ] {
            assert_eq!(Folder::new(written).0, name, "{written}");
        }
    }
}
