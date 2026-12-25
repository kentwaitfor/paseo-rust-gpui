//! Names and places for new worktrees, and what they start from.

use std::collections::BTreeSet;

use super::{BadName, NewName, Offered};

mod words;

/// How long a name can be that is made from a text.
const LONGEST: usize = 50;
/// The letters of a project's folder.
const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// What somebody wants a new worktree for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wanted {
    /// A new branch.
    New {
        /// Without one, the name of the worktree.
        name: Option<String>,
        /// Without one, the main branch of the repository.
        base: Option<String>,
    },
    /// A branch that is there already.
    Known(String),
    /// The branch of a pull request.
    Offered(Offered),
    /// A new branch on top of a pull request.
    After {
        /// Without one, the name of the worktree.
        name: Option<String>,
        offered: Offered,
    },
}

impl NewName {
    /// The closest name that a branch may have.
    pub fn simplified(text: &str) -> Result<Self, BadName> {
        Self::new(&simplify(text))
    }

    /// Two words. `pick` chooses one of so many.
    pub fn random(mut pick: impl FnMut(usize) -> usize) -> Self {
        let mut word = |words: &[&'static str]| words[pick(words.len()) % words.len()];
        Self(format!("{}-{}", word(&words::KINDS), word(&words::ANIMALS)))
    }
}

fn simplify(text: &str) -> String {
    let text = text.to_lowercase();
    let is_other = |letter: char| !letter.is_ascii_lowercase() && !letter.is_ascii_digit();
    let parts: Vec<&str> = text
        .split(is_other)
        .filter(|part| !part.is_empty())
        .collect();
    let name = parts.join("-");
    let Some(start) = name.get(..LONGEST).filter(|_| name.len() > LONGEST) else {
        return name;
    };
    match start.rfind('-') {
        // A whole word less, if that leaves enough.
        Some(end) if end > LONGEST / 2 => start[..end].to_owned(),
        _ => start.trim_end_matches('-').to_owned(),
    }
}

/// The name itself, or else one with a number that no local branch stands in the way of. `a` stands in the way of
/// `a/b`, and the other way round, because Git keeps branches like files.
pub fn free_name(name: &str, branches: &BTreeSet<&str>) -> String {
    let asked: Vec<&str> = name.split('/').collect();
    let mut parts: Vec<String> = asked.iter().map(|&part| part.to_owned()).collect();
    for number in 1.. {
        let name = parts.join("/");
        let above = (0..parts.len()).find(|&last| branches.contains(&*parts[..=last].join("/")));
        let below = format!("{name}/");
        let is_folder = branches.iter().any(|branch| branch.starts_with(&below));
        let taken = above.or_else(|| is_folder.then_some(parts.len() - 1));
        let Some(taken) = taken else {
            break;
        };
        parts[taken] = format!("{}-{number}", asked[taken]);
    }
    parts.join("/")
}

/// The folder for the worktrees of a repository. `digest` is the SHA-256 of the path of the repository.
pub fn folder_name(digest: &[u8; 32]) -> String {
    let [a, b, c, d, e, f, g, h, ..] = *digest;
    let mut rest = u64::from_be_bytes([a, b, c, d, e, f, g, h]);
    // Every number of this size fits in 13 digits. The first eight are the name.
    let mut name = [b'0'; 13];
    for digit in name.iter_mut().rev() {
        *digit = DIGITS[(rest % 36) as usize];
        rest /= 36;
    }
    name[..8].iter().map(|&digit| char::from(digit)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_made_from_any_text() {
        let long = "the quick brown fox jumps over the lazy dog and runs away";
        let cases = [
            ("  Fix: the Login!  ", "fix-the-login"),
            ("team/Ünï", "team-n"),
            ("--", ""),
            (long, "the-quick-brown-fox-jumps-over-the-lazy-dog-and"),
        ];
        for (text, name) in cases {
            assert_eq!(simplify(text), name);
        }
        assert_eq!(simplify(&"a".repeat(60)), "a".repeat(50));
        assert_eq!(NewName::simplified("?"), Err(BadName::Empty));
    }

    #[test]
    fn a_random_name_is_two_words() {
        let mut picks = [1, 0].into_iter();
        let name = NewName::random(|_| picks.next().unwrap());
        assert_eq!(name.as_str(), "amber-alpaca");
        for word in words::KINDS.iter().chain(&words::ANIMALS) {
            assert!(NewName::new(word).is_ok(), "{word}");
        }
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let free =
            |name: &str, branches: &[&str]| free_name(name, &branches.iter().copied().collect());
        assert_eq!(free("fix", &["main"]), "fix");
        assert_eq!(free("fix", &["fix"]), "fix-1");
        assert_eq!(free("fix", &["fix", "fix-1"]), "fix-2");
        assert_eq!(free("a/b", &["a"]), "a-1/b");
        assert_eq!(free("a", &["a/b"]), "a-1");
        assert_eq!(free("a/b", &["a", "a-1/b/c"]), "a-1/b-2");
    }

    #[test]
    fn folders_have_the_same_names_as_in_paseo() {
        let mut digest = [0; 32];
        assert_eq!(folder_name(&digest), "00000000");
        digest[..8].fill(255);
        // `BigInt(2) ** 64n - 1n` in base 36 is "3w5e11264sgsf".
        assert_eq!(folder_name(&digest), "3w5e1126");
    }
}
