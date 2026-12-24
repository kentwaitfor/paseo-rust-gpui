//! Suggests files and folders for a part of a name or path that somebody typed.

/// Folders that a search looks into although their names begin with a dot.
const OPEN_DOT_FOLDERS: [&str; 8] = [
    ".agents",
    ".claude",
    ".codex",
    ".cursor",
    ".github",
    ".opencode",
    ".paseo",
    ".vscode",
];
/// Folders full of files that nobody wrote by hand.
const NOISY_FOLDERS: [&str; 12] = [
    "node_modules",
    "venv",
    "env",
    "virtualenv",
    "dist",
    "build",
    "target",
    "out",
    "coverage",
    "vendor",
    "__pycache__",
    ".git",
];
/// Stands for "there is none" where less is better.
const NONE: usize = usize::MAX;
/// The last of these is a match that only has the letters in the right order.
const LOOSE: usize = 4;

/// Where a search looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    /// A path with a slash can be anywhere below, and nothing typed shows what is on top.
    Workspace,
    /// The user's home, also named `~`. Only a path from its top names a place.
    Home,
}

/// What somebody typed.
#[derive(Debug, PartialEq, Eq)]
pub struct Query {
    /// Whether this is a path and not a part of a name.
    pub is_path: bool,
    /// The folder that is typed in full.
    pub parent: String,
    /// What is typed of the name.
    name: String,
    pub whole: String,
    /// The disk's root and one folder: that folder is opened.
    pub opens: bool,
}

impl Query {
    /// `None` if there is nothing to look for in this area. `root` is where the search begins, and
    /// `named` is the same folder as somebody wrote it, perhaps through a link.
    pub fn new(typed: &str, root: &str, named: &str, area: Area) -> Option<Self> {
        let typed = typed.trim().replace('\\', "/");
        let mut whole = typed.clone();
        let mut is_rooted = false;
        if area == Area::Home
            && let Some(rest) = typed.strip_prefix('~')
            && (rest.is_empty() || rest.starts_with('/'))
        {
            is_rooted = true;
            whole = rest.trim_start_matches('/').into();
        }
        let is_absolute = whole.starts_with('/');
        if is_absolute {
            let path = resolved("/", &whole);
            let base = [root, named].into_iter().find(|one| holds(one, &path))?;
            let ends_open = whole.ends_with('/');
            whole = below(base, &path).into();
            is_rooted = true;
            if ends_open && whole != "." {
                whole.push('/');
            }
        }
        if let Some(rest) = whole.strip_prefix("./") {
            is_rooted = true;
            whole = rest.trim_start_matches('/').into();
        }
        while whole.contains("//") {
            whole = whole.replace("//", "/");
        }
        if whole == "." {
            is_rooted = true;
            whole.clear();
        }
        if whole.is_empty() && !is_rooted && area == Area::Home {
            return None;
        }
        let opens = is_absolute && root == "/" && !whole.is_empty() && !whole.contains('/');
        let is_path =
            whole.is_empty() || is_rooted || (area == Area::Workspace && whole.contains('/'));
        let (parent, name) = match whole.rsplit_once('/') {
            _ if opens => (&*whole, ""),
            Some(both) if is_path => both,
            _ => ("", &*whole),
        };
        Some(Self {
            is_path,
            parent: parent.into(),
            name: name.into(),
            opens,
            whole: whole.clone(),
        })
    }

    /// Whether a path ends with what was typed, in whole names.
    pub fn ends(&self, path: &str) -> bool {
        let names = |text: &str| -> Vec<_> {
            let text = text.to_lowercase();
            let names = text.split('/').filter(|name| !name.is_empty());
            names.map(str::to_owned).collect()
        };
        let asked = names(&self.whole);
        !asked.is_empty() && names(path).ends_with(&asked)
    }

    /// How well a path fits, from the folder of the search. `None` if it does not.
    /// `all` counts what is typed anywhere in the path, and otherwise only at its beginning.
    pub fn rank(&self, path: &str, all: bool) -> Option<Rank> {
        let depth = path.split('/').count();
        let asked = if self.is_path {
            &self.whole
        } else {
            &self.name
        };
        let rank = |tier, segment, offset, spread| {
            Some(Rank {
                tier,
                segment,
                offset,
                spread,
                depth,
            })
        };
        if self.whole.is_empty() {
            // Everything fits equally well.
            return rank(0, NONE, 0, NONE);
        }
        let score = score_path(asked, path);
        let by_score = || {
            let score = score.as_ref()?;
            rank(score.tier.min(LOOSE), NONE, score.offset, score.spread)
        };
        if self.is_path {
            return by_score();
        }
        let (asked, path) = (asked.to_lowercase(), path.to_lowercase());
        let names: Vec<_> = path.split('/').collect();
        let offset = path
            .find(&asked)
            .map_or(NONE, |at| path[..at].chars().count());
        let spread = names.last().and_then(|name| skipped(&asked, name));
        let fits: [&dyn Fn(&&str) -> bool; 3] = [
            &|name| *name == asked,
            &|name| name.starts_with(&asked),
            &|name| name.contains(&asked),
        ];
        for (tier, fit) in fits.into_iter().enumerate() {
            if let Some(segment) = names.iter().position(fit) {
                return rank(tier, segment, offset, spread.unwrap_or(NONE));
            }
        }
        if if all { offset != NONE } else { offset == 0 } {
            return rank(3, NONE, offset, spread.unwrap_or(NONE));
        }
        match spread {
            Some(spread) => rank(LOOSE, NONE, offset, spread),
            None => by_score(),
        }
    }

    /// Whether a match is good enough to stop looking in a large folder.
    pub fn is_clear(&self, rank: &Rank) -> bool {
        rank.tier < LOOSE || rank.spread <= self.whole.chars().count() * 2
    }
}

/// How well something fits. Less is better.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    tier: usize,
    segment: usize,
    offset: usize,
    spread: usize,
    depth: usize,
}

/// Whether a search finds a file or looks into a folder of this name.
pub fn is_open(name: &str, is_folder: bool, area: Area) -> bool {
    if !name.starts_with('.') {
        return !is_folder || !NOISY_FOLDERS.contains(&name);
    }
    is_folder && area == Area::Workspace && OPEN_DOT_FOLDERS.contains(&name)
}

/// Whether a path is `folder` or in it.
pub fn holds(folder: &str, path: &str) -> bool {
    let rest = path.strip_prefix(folder.trim_end_matches('/'));
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// A path from `folder`, or `.` for the folder.
pub fn below<'a>(folder: &str, path: &'a str) -> &'a str {
    let rest = path.strip_prefix(folder.trim_end_matches('/'));
    match rest.unwrap_or(path).trim_start_matches('/') {
        "" => ".",
        rest => rest,
    }
}

/// A path that starts at `base`, without `.` and `..`.
pub fn resolved(base: &str, path: &str) -> String {
    let mut names = vec![];
    let base = if path.starts_with('/') { "" } else { base };
    for name in base.split('/').chain(path.split('/')) {
        match name {
            "" | "." => {}
            ".." => {
                names.pop();
            }
            name => names.push(name),
        }
    }
    format!("/{}", names.join("/"))
}

struct Score {
    tier: usize,
    offset: usize,
    spread: usize,
}

/// Also finds a path when only its letters and digits are typed.
fn score_path(asked: &str, path: &str) -> Option<Score> {
    let asked: Vec<_> = asked.to_lowercase().chars().collect();
    let path: Vec<_> = path.to_lowercase().chars().collect();
    if let Some(score) = score(&asked, &path) {
        return Some(score);
    }
    let plain = |text: &[char]| -> (Vec<usize>, Vec<char>) {
        let letters = text.iter().copied().enumerate();
        letters
            .filter(|(_, one)| one.is_ascii_alphanumeric())
            .unzip()
    };
    let ((_, asked), (places, path)) = (plain(&asked), plain(&path));
    if asked.is_empty() {
        return None;
    }
    let mut score = score(&asked, &path)?;
    score.offset = places.get(score.offset).copied().unwrap_or(score.offset);
    Some(score)
}

fn score(asked: &[char], text: &[char]) -> Option<Score> {
    if asked == text || asked.is_empty() {
        return Some(Score {
            tier: 0,
            offset: 0,
            spread: NONE,
        });
    }
    let is_edge = |at: Option<&char>| at.is_none_or(|one| !one.is_ascii_alphanumeric());
    let found = text.windows(asked.len()).enumerate();
    let found = found.filter(|(_, part)| *part == asked).map(|(at, _)| {
        let begins = at == 0 || is_edge(text.get(at - 1));
        let ends = is_edge(text.get(at + asked.len()));
        let tier = match (begins, ends) {
            (true, true) => 1,
            _ if at == 0 => 2,
            (true, false) => 3,
            _ => 4,
        };
        (tier, at)
    });
    if let Some((tier, offset)) = found.min() {
        return Some(Score {
            tier,
            offset,
            spread: NONE,
        });
    }
    // The letters in their order, within one word.
    let (mut next, mut first) = (0, 0);
    for (at, letter) in text.iter().enumerate() {
        if letter.is_whitespace() {
            next = 0;
        } else if *letter == asked[next] {
            if next == 0 {
                first = at;
            }
            next += 1;
            if next == asked.len() {
                return Some(Score {
                    tier: 5,
                    offset: first,
                    spread: at - first + 1,
                });
            }
        }
    }
    None
}

/// How many letters are passed over to find the asked ones in their order.
fn skipped(asked: &str, name: &str) -> Option<usize> {
    let mut letters = name.chars().enumerate();
    let mut last = None;
    for letter in asked.chars() {
        last = Some(letters.find(|(_, one)| *one == letter)?.0);
    }
    Some(last? + 1 - asked.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(typed: &str, area: Area) -> Option<(bool, String, String)> {
        let query = Query::new(typed, "/real/top", "/top", area)?;
        Some((query.is_path, query.parent, query.whole))
    }

    #[test]
    fn a_path_names_a_place_and_a_word_does_not() {
        let expected = |is_path, parent: &str, whole: &str| {
            Some((is_path, parent.to_owned(), whole.to_owned()))
        };
        for (typed, area, found) in [
            ("", Area::Home, None),
            ("", Area::Workspace, expected(true, "", "")),
            ("~", Area::Home, expected(true, "", "")),
            ("~/dev/pa", Area::Home, expected(true, "dev", "dev/pa")),
            ("dev/pa", Area::Home, expected(false, "", "dev/pa")),
            ("dev\\pa", Area::Workspace, expected(true, "dev", "dev/pa")),
            ("./a//b", Area::Home, expected(true, "a", "a/b")),
            (".", Area::Home, expected(true, "", "")),
            ("/top/dev/", Area::Home, expected(true, "dev", "dev/")),
            ("/real/top/x/../y", Area::Home, expected(true, "", "y")),
            ("/other", Area::Home, None),
            ("~x", Area::Home, expected(false, "", "~x")),
        ] {
            assert_eq!(query(typed, area), found, "{typed}");
        }
        assert!(Query::new("/usr", "/", "/", Area::Home).unwrap().opens);
    }

    #[test]
    fn better_matches_come_first() {
        let order = |typed: &str, area, mut paths: Vec<&'static str>| {
            let query = Query::new(typed, "/", "/", area).unwrap();
            paths.retain(|path| query.rank(path, false).is_some());
            paths.sort_by_key(|path| query.rank(path, false));
            paths
        };
        let paths = vec!["a/xread", "rxead", "none", "b/readme", "read", "c/d/read"];
        let expected = ["read", "c/d/read", "b/readme", "a/xread", "rxead"];
        assert_eq!(order("read", Area::Workspace, paths), expected);
        let paths = vec!["x/src/main.rs", "src/main.rs", "src/other.rs"];
        let expected = ["src/main.rs", "x/src/main.rs"];
        assert_eq!(order("src/main", Area::Workspace, paths), expected);
        assert_eq!(
            order("srcmain", Area::Workspace, vec!["a/src/main.rs"]),
            ["a/src/main.rs"]
        );
    }

    #[test]
    fn a_path_can_be_asked_for_by_its_end() {
        let query = Query::new("Src/a.rs", "/", "/", Area::Workspace).unwrap();
        assert!(query.ends("x/src/a.rs"));
        assert!(!query.ends("x/other-src/a.rs"));
        assert!(!query.ends("a.rs"));
    }

    #[test]
    fn paths_are_read_without_the_disk() {
        assert_eq!(resolved("/a/b", "../c/./d"), "/a/c/d");
        assert_eq!(resolved("/a", "/x/.."), "/");
        assert!(holds("/", "/a") && holds("/a", "/a") && !holds("/a", "/ab"));
        assert_eq!((below("/a", "/a/b"), below("/a", "/a")), ("b", "."));
        assert!(is_open(".github", true, Area::Workspace));
        assert!(!is_open(".github", true, Area::Home));
        assert!(!is_open("target", true, Area::Home) && is_open("target", false, Area::Home));
    }
}
