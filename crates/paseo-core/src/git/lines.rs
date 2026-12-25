//! How many lines a workspace changed.

use super::{REMOTES, branch_name};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lines {
    pub added: u64,
    pub deleted: u64,
}

impl Lines {
    /// Reads what `git diff --shortstat` prints, and adds the lines of new files that Git does not know yet.
    /// `None` if there is no line.
    pub fn read(printed: &str, new: u64) -> Option<Self> {
        let count = |of: &str| {
            let part = printed.split(',').find(|part| part.contains(of))?;
            part.split_whitespace().next()?.parse().ok()
        };
        let known = |of| count(of).unwrap_or(0);
        let lines = Self {
            added: known(" insertion") + new,
            deleted: known(" deletion"),
        };
        (lines != Self::default()).then_some(lines)
    }

    /// The branch that the lines of `branch` are counted against. `base` has the name of its base, and the full
    /// name of what is there. A branch that is its own base is compared with the one at the remote.
    pub fn compared_with(branch: &str, base: Option<(&str, Option<&str>)>) -> Option<String> {
        let (name, there) = base.unzip();
        let there = there.flatten();
        if name.is_some_and(|name| name != branch) {
            return there.map(str::to_owned);
        }
        let same = there.filter(|there| there.starts_with(REMOTES) && branch_name(there) == branch);
        Some(same.map_or_else(|| format!("{REMOTES}origin/{branch}"), str::to_owned))
    }
}

/// The lines in a file. The last one counts without an end too.
pub fn count_lines(content: &[u8]) -> u64 {
    let ends = content.iter().filter(|byte| **byte == b'\n').count();
    let is_open = content.last().is_some_and(|last| *last != b'\n');
    ends as u64 + u64::from(is_open)
}

/// Guesses from the beginning of a file whether it is something else than text.
pub fn looks_binary(start: &[u8]) -> bool {
    let is_odd = |byte: &&u8| matches!(byte, 1..7 | 15..32 | 127);
    start.contains(&0) || start.iter().filter(is_odd).count() * 10 > start.len() * 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_git_counted() {
        let lines = |added, deleted| Some(Lines { added, deleted });
        let both = " 3 files changed, 12 insertions(+), 1 deletion(-)";
        assert_eq!(Lines::read(both, 0), lines(12, 1));
        assert_eq!(Lines::read(both, 5), lines(17, 1));
        assert_eq!(
            Lines::read(" 1 file changed, 2 deletions(-)", 0),
            lines(0, 2)
        );
        assert_eq!(Lines::read("", 4), lines(4, 0));
        // Such as a picture, or other rights of a file.
        let nothing = " 1 file changed, 0 insertions(+), 0 deletions(-)";
        for printed in ["", nothing] {
            assert_eq!(Lines::read(printed, 0), None);
        }
    }

    #[test]
    fn a_branch_is_compared_with_its_base_or_else_with_itself_at_the_remote() {
        let with = |branch, base| Lines::compared_with(branch, base);
        let of = |name: &str| Some(name.to_owned());
        let main = "refs/remotes/origin/main";
        assert_eq!(with("side", Some(("main", Some(main)))), of(main));
        assert_eq!(with("side", Some(("main", None))), None);
        assert_eq!(with("main", Some(("main", Some(main)))), of(main));
        let there = "refs/remotes/there/main";
        assert_eq!(with("main", Some(("main", Some(there)))), of(there));
        assert_eq!(
            with("main", Some(("main", Some("refs/heads/main")))),
            of(main)
        );
        assert_eq!(with("side", None), of("refs/remotes/origin/side"));
        // This names the branch itself, so only what is not committed counts.
        let own = "refs/heads/main";
        assert_eq!(with("main", Some((own, Some(own)))), of(own));
    }

    #[test]
    fn counts_the_lines_of_a_file() {
        for (content, lines) in [("", 0), ("a", 1), ("a\n", 1), ("a\r\nb", 2), ("\n\n", 2)] {
            assert_eq!(count_lines(content.as_bytes()), lines, "{content:?}");
        }
    }

    #[test]
    fn text_has_few_odd_characters() {
        assert!(!looks_binary(b""));
        assert!(!looks_binary(b"text\t\x1b[0m and more\r\n"));
        assert!(!looks_binary(b"\x01\x02\x03 sevens"));
        assert!(looks_binary(b"\x01\x02\x03\x04 seven"));
        assert!(looks_binary(b"a long text with a zero\0"));
    }
}
