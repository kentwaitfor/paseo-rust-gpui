//! Commands of agents after which a repository or its code host may be another one, although no file here changed.

/// For each program, what it does and with which last word.
const CHANGES: [(&str, &[&str], &[&str]); 5] = [
    ("git", &[], &["push", "fetch"]),
    (
        "gh",
        &["pr"],
        &["merge", "close", "create", "edit", "comment", "review"],
    ),
    (
        "glab",
        &["mr"],
        &["merge", "close", "create", "update", "note", "approve"],
    ),
    (
        "tea",
        &["pr"],
        &["merge", "close", "create", "edit", "comment", "review"],
    ),
    (
        "fj",
        &["pr"],
        &["merge", "close", "create", "edit", "comment", "review"],
    ),
];

/// Whether a shell command may push, fetch, or change a pull request. As in Paseo, only the plain form counts, and
/// `git -C folder push` does not.
pub fn reaches_out(command: &str) -> bool {
    let command = command.to_lowercase();
    let words: Vec<&str> = command.split_whitespace().collect();
    CHANGES.iter().any(|(program, between, last)| {
        words.windows(between.len() + 2).any(|words| {
            let [first, middle @ .., end] = words else {
                return false;
            };
            ends_with_word(first, program)
                && middle == *between
                && last.iter().any(|last| starts_with_word(end, last))
        })
    })
}

fn ends_with_word(text: &str, word: &str) -> bool {
    let before = text.strip_suffix(word);
    before.is_some_and(|before| !before.ends_with(is_letter))
}

fn starts_with_word(text: &str, word: &str) -> bool {
    let after = text.strip_prefix(word);
    after.is_some_and(|after| !after.starts_with(is_letter))
}

fn is_letter(char: char) -> bool {
    char.is_ascii_alphanumeric() || char == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_commands_that_reach_out() {
        for command in [
            "git push",
            "cd a && GIT  Push origin main",
            "(/usr/bin/git\nfetch)",
            "git push;ls",
            "gh pr merge 12 --squash",
            "x=$(gh pr create)",
            "glab mr note 3",
            "tea pr close 1",
            "fj pr review 2",
        ] {
            assert!(reaches_out(command), "{command}");
        }
        for command in [
            "",
            "git",
            "git commit",
            "git -C a push",
            "git pushed",
            "git push_all",
            "legit push",
            "gh pr view",
            "gh merge",
            "gh mr merge",
            "glab pr merge",
            "gh pr x merge",
        ] {
            assert!(!reaches_out(command), "{command}");
        }
    }
}
