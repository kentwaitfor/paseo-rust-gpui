//! What a fetch would change, as Git says before it does anything.

use std::collections::HashMap;
use std::fmt::Write;

/// The branches and tags that a fetch would change.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    /// The remote does not have these any more.
    pub gone: Vec<Moved>,
    pub updates: Vec<Moved>,
    /// Git does not want to change these.
    pub rejected: Vec<String>,
}

/// A branch or tag that is somewhere else now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub name: String,
    pub old: String,
    pub new: String,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum BadNews {
    #[error("Unrecognized git fetch --porcelain row: {0:?}")]
    Row(String),
    #[error("Git fetch planned two different values for {0}")]
    Two(String),
}

impl News {
    /// Reads what `git fetch --dry-run --porcelain` prints.
    pub fn read(printed: &str) -> Result<Self, BadNews> {
        let mut news = Self::default();
        let mut planned: HashMap<String, usize> = HashMap::new();
        for row in printed.split('\n').filter(|row| !row.is_empty()) {
            let (flag, moved) = read_row(row).ok_or_else(|| BadNews::Row(row.to_owned()))?;
            // Git also says what it fetched for a branch that has no name for it here.
            if flag == '=' || moved.name == "FETCH_HEAD" {
                continue;
            }
            match flag {
                '!' => news.rejected.push(moved.name),
                '-' => news.gone.push(moved),
                // Git says tags twice that come with a branch.
                _ => match planned.get(&moved.name) {
                    Some(&at) if news.updates[at].new != moved.new => {
                        return Err(BadNews::Two(moved.name));
                    }
                    Some(_) => {}
                    None => {
                        planned.insert(moved.name.clone(), news.updates.len());
                        news.updates.push(moved);
                    }
                },
            }
        }
        Ok(news)
    }

    /// Whether what `git fetch --dry-run` said for people has a branch or tag that Git rejects.
    pub fn has_rejected(said: &str) -> bool {
        said.lines().any(|line| line.starts_with(" ! "))
    }

    /// Whether this Git can say all this. `version` is what `git --version` prints.
    pub fn is_told_by(version: &str) -> bool {
        let number = version.trim_start().strip_prefix("git version ");
        let Some((major, rest)) = number.and_then(|number| number.split_once('.')) else {
            return false;
        };
        let end = rest.find(|digit: char| !digit.is_ascii_digit());
        let minor = &rest[..end.unwrap_or(rest.len())];
        match (major.parse::<u32>(), minor.parse::<u32>()) {
            (Ok(major), Ok(minor)) => (major, minor) >= (2, 41),
            _ => false,
        }
    }
}

impl Moved {
    /// What `git update-ref --stdin -z` reads to forget these. It fails if one was moved since.
    pub fn deletions(moved: &[Self]) -> String {
        moved.iter().fold(String::new(), |mut all, one| {
            let _ = write!(all, "delete {}\0{}\0", one.name, one.old);
            all
        })
    }

    /// The same to move them.
    pub fn updates(moved: &[Self]) -> String {
        moved.iter().fold(String::new(), |mut all, one| {
            let _ = write!(all, "update {}\0{}\0{}\0", one.name, one.new, one.old);
            all
        })
    }

    /// Whether nobody moved it since. `now` is where it is, if it is there.
    pub fn is_untouched(&self, now: Option<&str>) -> bool {
        match now {
            Some(now) => now == self.old,
            None => self.old.bytes().all(|digit| digit == b'0'),
        }
    }
}

/// `<flag> <old> <new> <name>`. The flag can be a space.
fn read_row(row: &str) -> Option<(char, Moved)> {
    let flag = row.chars().next()?;
    let mut parts = row[flag.len_utf8()..].strip_prefix(' ')?.split(' ');
    let (old, new, name) = (parts.next()?, parts.next()?, parts.next()?);
    let is_id = |id: &str| {
        !id.is_empty()
            && id
                .bytes()
                .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'))
    };
    let is_whole = " +-*t!=".contains(flag)
        && is_id(old)
        && is_id(new)
        && !name.is_empty()
        && parts.next().is_none();
    let moved = Moved {
        name: name.to_owned(),
        old: old.to_owned(),
        new: new.to_owned(),
    };
    is_whole.then_some((flag, moved))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(name: &str, old: &str, new: &str) -> Moved {
        let [name, old, new] = [name, old, new].map(str::to_owned);
        Moved { name, old, new }
    }

    #[test]
    fn reads_what_a_fetch_would_change() {
        let printed = "  1a 2b refs/remotes/origin/main\n\
            + 1a 3c refs/remotes/origin/forced\n\
            * 00 4d refs/remotes/origin/new\n\
            * 00 5e refs/tags/v1\n\
            * 00 5e refs/tags/v1\n\
            - 6f 00 refs/remotes/origin/gone\n\
            ! 1a 2b refs/remotes/origin/not\n\
            = 1a 1a refs/remotes/origin/same\n\
            * 00 2b FETCH_HEAD\n";
        let news = News::read(printed).unwrap();
        let updates = [
            moved("refs/remotes/origin/main", "1a", "2b"),
            moved("refs/remotes/origin/forced", "1a", "3c"),
            moved("refs/remotes/origin/new", "00", "4d"),
            moved("refs/tags/v1", "00", "5e"),
        ];
        assert_eq!(news.updates, updates);
        assert_eq!(news.gone, [moved("refs/remotes/origin/gone", "6f", "00")]);
        assert_eq!(news.rejected, ["refs/remotes/origin/not"]);
        assert_eq!(News::read(""), Ok(News::default()));
        let two = "* 00 5e refs/tags/v1\n* 00 6f refs/tags/v1";
        assert_eq!(
            News::read(two),
            Err(BadNews::Two("refs/tags/v1".to_owned()))
        );
        for bad in [
            "? 1a 2b a",
            "* 1a 2b",
            "* 1a 2b a b",
            "* xy 2b a",
            "*",
            "é 1a 2b a",
        ] {
            assert_eq!(News::read(bad), Err(BadNews::Row(bad.to_owned())));
        }
    }

    #[test]
    fn a_name_with_an_unusual_space_is_one_name() {
        let news = News::read("* 00 1a refs/remotes/origin/a\u{a0}b").unwrap();
        assert_eq!(news.updates[0].name, "refs/remotes/origin/a\u{a0}b");
    }

    #[test]
    fn writes_changes_that_fail_if_somebody_was_faster() {
        let all = [moved("refs/a", "1a", "2b"), moved("refs/b", "00", "3c")];
        assert_eq!(
            Moved::updates(&all),
            "update refs/a\x002b\x001a\0update refs/b\x003c\x0000\0"
        );
        assert_eq!(Moved::deletions(&all[..1]), "delete refs/a\x001a\0");
        assert!(all[0].is_untouched(Some("1a")) && all[1].is_untouched(None));
        assert!(!all[0].is_untouched(Some("2b")) && !all[0].is_untouched(None));
    }

    #[test]
    fn older_versions_cannot_say_it() {
        for (version, can) in [
            ("git version 2.41.0", true),
            ("git version 2.54.0 (Apple Git-156)", true),
            ("git version 3.0.rc1", true),
            ("git version 2.40.9", false),
            ("git version 2", false),
            ("", false),
        ] {
            assert_eq!(News::is_told_by(version), can, "{version}");
        }
        assert!(News::has_rejected("From a\n ! [rejected] a -> b\n"));
        assert!(!News::has_rejected("From a\n * [new branch] a -> b!\n"));
    }
}
