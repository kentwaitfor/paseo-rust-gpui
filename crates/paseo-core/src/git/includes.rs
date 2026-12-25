//! Which ignored files a project wants in every new worktree. Its `.worktreeinclude` names them like a `.gitignore`.
//! Git decides what a pattern matches. This only finds out where Git has to search.

/// Where the patterns are, from the top of a checkout.
pub const INCLUDES: &str = ".worktreeinclude";
/// How many letters Git gets in one command.
const LONGEST: usize = 16_000;

/// The patterns of a project that select something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Includes {
    patterns: Vec<String>,
    /// Git treats large and small letters alike in this repository.
    ignores_case: bool,
}

/// Why a file does not go into a worktree.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Refusing to copy \"{0}\": invalid relative destination path")]
pub struct BadPath(pub String);

impl Includes {
    pub fn read(text: &str, ignores_case: bool) -> Self {
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let lines = text.lines().map(str::trim_end);
        let patterns = lines.filter(|line| !line.is_empty() && !line.starts_with(['#', '!']));
        Self {
            patterns: patterns.map(str::to_owned).collect(),
            ignores_case,
        }
    }

    /// The narrowest places to search in a folder that Git ignores as a whole. The path of the folder ends with a
    /// slash. Without a pattern that names something in it, there are none, so that nobody walks through a large
    /// folder for nothing.
    pub fn places_in(&self, folder: &str) -> Vec<String> {
        let folder = self.fold(folder);
        let patterns = self.patterns.iter();
        let places = patterns.filter_map(|pattern| place_in(&folder, &self.fold(pattern)));
        places.collect()
    }

    /// What Git has to be asked about these places, in as many commands as it takes.
    pub fn searches(&self, places: &[String]) -> Vec<Vec<String>> {
        let kind = match self.ignores_case {
            true => ":(literal,icase)",
            false => ":(literal)",
        };
        let mut all: Vec<Vec<String>> = Vec::new();
        let mut length = 0;
        for place in places {
            let place = format!("{kind}{place}");
            length += place.len() + 1;
            match all.last_mut() {
                Some(places) if length <= LONGEST => places.push(place),
                _ => {
                    length = place.len() + 1;
                    all.push(vec![place]);
                }
            }
        }
        all
    }

    /// Git only knows the large and small letters of ASCII.
    fn fold(&self, text: &str) -> String {
        match self.ignores_case {
            true => text.to_ascii_lowercase(),
            false => text.to_owned(),
        }
    }
}

/// A pattern with a slash before its end starts at the top of the checkout. So it can only match something in the
/// folder if one of the two starts with the other.
fn place_in(folder: &str, pattern: &str) -> Option<String> {
    let pattern = pattern.strip_prefix('/').unwrap_or(pattern);
    let depth = |path: &str| path.strip_suffix('/').unwrap_or(path).split('/').count();
    // Without `**`, it matches only paths that are exactly as deep.
    let is_too_deep = !pattern.contains("**") && depth(folder) >= depth(pattern);
    if depth(pattern) < 2 || is_too_deep {
        return None;
    }
    let (plain, is_whole) = match pattern.find(['*', '?', '[', '\\']) {
        Some(end) => (&pattern[..end], false),
        None => (pattern, true),
    };
    if !plain.starts_with(folder) && !folder.starts_with(plain) {
        return None;
    }
    let place = match is_whole {
        true => plain,
        false => &plain[..plain.rfind('/').map_or(0, |slash| slash + 1)],
    };
    let place = if place.len() > folder.len() {
        place
    } else {
        folder
    };
    Some(place.to_owned())
}

/// The names of the folders on the way to a file, and its own. Nothing here can lead out of the worktree.
pub fn steps(file: &str) -> Result<Vec<&str>, BadPath> {
    let steps: Vec<&str> = file.split('/').collect();
    match steps.iter().any(|step| matches!(*step, "" | "." | "..")) {
        true => Err(BadPath(file.to_owned())),
        false => Ok(steps),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(patterns: &str, folder: &str) -> Vec<String> {
        Includes::read(patterns, false).places_in(folder)
    }

    #[test]
    fn searches_only_where_a_pattern_can_match() {
        for (pattern, folder, expected) in [
            (".env", "node_modules/", None),
            ("**/.env", "node_modules/", Some("node_modules/")),
            ("*/.env", "node_modules/", Some("node_modules/")),
            ("*/.env", "apps/build/", None),
            (
                "node_modules/a/.env",
                "node_modules/",
                Some("node_modules/a/.env"),
            ),
            (
                "/node_modules/.cache/",
                "node_modules/",
                Some("node_modules/.cache/"),
            ),
            (
                "node_modules/a/b*/c",
                "node_modules/",
                Some("node_modules/a/"),
            ),
            ("config/*.json", "config/", Some("config/")),
            ("config/*.json", "configs/", None),
            ("apps/*/.env", "apps/web/node_modules/", None),
            ("apps/**", "apps/web/build/", Some("apps/web/build/")),
            ("# a/b", "a/", None),
            ("!a/b", "a/", None),
        ] {
            let expected: Vec<_> = expected.map(str::to_owned).into_iter().collect();
            assert_eq!(places(pattern, folder), expected, "{pattern} in {folder}");
        }
        let all = places("\u{FEFF}a/b  \r\n\r\na/c", "a/");
        assert_eq!(all, ["a/b", "a/c"]);
    }

    #[test]
    fn large_and_small_letters_can_be_alike() {
        let includes = Includes::read("config/A.json\nÉTÉ/a", true);
        assert_eq!(includes.places_in("Config/"), ["config/a.json"]);
        assert_eq!(includes.places_in("ÉTÉ/"), ["ÉtÉ/a"]);
        let searches = includes.searches(&["config/a.json".into()]);
        assert_eq!(searches, [[":(literal,icase)config/a.json"]]);
        assert!(places("config/a", "Config/").is_empty());
    }

    #[test]
    fn a_long_list_takes_more_than_one_command() {
        let includes = Includes::read("", false);
        assert!(includes.searches(&[]).is_empty());
        let places: Vec<_> = (0..250).map(|_| "x".repeat(100)).collect();
        let searches = includes.searches(&places);
        let sizes: Vec<_> = searches.iter().map(Vec::len).collect();
        assert_eq!(sizes, [144, 106]);
        let long = vec!["x".repeat(20_000); 2];
        assert_eq!(includes.searches(&long).len(), 2);
    }

    #[test]
    fn no_file_leads_out_of_the_worktree() {
        assert_eq!(steps("a/.env").unwrap(), ["a", ".env"]);
        for bad in ["", "/a", "a/", "a//b", "../a", "a/../b", "./a"] {
            assert_eq!(steps(bad), Err(BadPath(bad.into())));
        }
    }
}
