//! What a terminal is called.

/// The names of the programs that are only there to run what comes after them.
const INTERPRETERS: [&str; 11] = [
    "bash", "bun", "deno", "node", "nodejs", "python", "python3", "ruby", "sh", "tsx", "zsh",
];

const PACKAGE_MANAGERS: [(&str, &str); 7] = [
    ("bun.js", "bun"),
    ("npm-cli.js", "npm"),
    ("npx-cli.js", "npx"),
    ("pnpm.cjs", "pnpm"),
    ("pnpm.js", "pnpm"),
    ("yarn.cjs", "yarn"),
    ("yarn.js", "yarn"),
];

/// What JavaScript takes for white space.
pub fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
}

/// A title that somebody chose. `None` if there is nothing in it.
pub fn chosen(title: &str) -> Option<&str> {
    Some(title.trim_matches(is_space)).filter(|title| !title.is_empty())
}

/// A title for a command line, without folders and without what only starts the real program.
pub fn of_command(line: &str) -> Option<String> {
    let words: Vec<String> = line
        .split(is_space)
        .filter(|word| !word.is_empty())
        .map(without_folder)
        .collect();
    let whole = || chosen(&words.join(" ")).map(str::to_owned);
    // Nothing is left of a word such as `/`.
    let named: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|word| !word.is_empty())
        .collect();
    let mut rest = &named[..];
    while let [first, after @ ..] = rest
        && *first == "env"
    {
        let settings = after.iter().take_while(|word| setting(word) > 0).count();
        rest = &after[settings..];
    }
    let [first, second, after @ ..] = rest else {
        return whole();
    };
    if !INTERPRETERS.contains(first) {
        return whole();
    }
    let manager = PACKAGE_MANAGERS.iter().find(|(script, _)| script == second);
    let name = match manager {
        Some((_, name)) => name,
        None if second.starts_with('-') => return whole(),
        None => second,
    };
    Some([&[*name], after].concat().join(" "))
}

/// The length of `NAME=` at the start of a word, or 0.
fn setting(word: &str) -> usize {
    let is_name = |name: &str| {
        !name.starts_with(|first: char| first.is_ascii_digit())
            && !name.is_empty()
            && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
    };
    match word.split_once('=') {
        Some((name, _)) if is_name(name) => name.len() + 1,
        _ => 0,
    }
}

/// `"X=/a/b"` becomes `"X=b"`.
fn without_folder(word: &str) -> String {
    let quote = ['"', '\'']
        .into_iter()
        .find(|quote| word.len() > 1 && word.starts_with(*quote) && word.ends_with(*quote));
    let inside = quote.map_or(word, |_| &word[1..word.len() - 1]);
    // `NAME=` alone sets nothing, so it is taken as a word.
    let name = Some(setting(inside)).filter(|length| *length < inside.len());
    let (name, value) = inside.split_at(name.unwrap_or(0));
    if !value.contains('/') {
        return word.to_owned();
    }
    let value = value.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let quote = quote.map(String::from).unwrap_or_default();
    format!("{quote}{name}{value}{quote}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_called_by_what_it_really_runs() {
        for (line, title) in [
            ("   /usr/local/bin/npm   run   dev   ", "npm run dev"),
            (
                "/usr/local/bin/node /lib/node_modules/npm/bin/npm-cli.js run dev",
                "npm run dev",
            ),
            (
                "/usr/bin/env FOO=bar /bin/node /tmp/npm-cli.js test",
                "npm test",
            ),
            (
                "/usr/bin/python3 /tmp/server.py --port 3000",
                "server.py --port 3000",
            ),
            ("/bin/bash /tmp/dev.sh", "dev.sh"),
            ("/bin/bash -c /tmp/dev.sh", "bash -c dev.sh"),
            ("/bin/bash", "bash"),
            ("ls '/a/b/' \"X=/c/d\" Y=/e", "ls 'b' \"X=d\" Y=e"),
            ("env A=1 B=2", "env A=1 B=2"),
            ("env env A=1 vim 1=/a /", "env env A=1 vim a"),
            ("env env A=1 sh x", "x"),
        ] {
            assert_eq!(of_command(line).as_deref(), Some(title), "{line}");
        }
        assert_eq!(of_command(" \u{feff} "), None);
    }
}
