//! What stands before a Markdown text, between lines of three dashes.
//!
//! It is YAML, of which this reads what such headers have: names with a value, a list, or some more names. If there is
//! anything else, all of it stays in the text.

/// A name and what it stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub value: String,
}

/// Takes the front matter from a text, and gives the text after it.
pub fn front_matter(source: &str) -> (Vec<Entry>, &str) {
    split(source)
        .and_then(|(header, body)| Some((entries(header)?, body)))
        .unwrap_or((Vec::new(), source))
}

fn split(source: &str) -> Option<(&str, &str)> {
    let is_fence = |line: &str| line.trim_end_matches(['\r', ' ', '\t']) == "---";
    let start = source.strip_prefix('\u{feff}').unwrap_or(source);
    let (first, rest) = start.split_once('\n')?;
    if !is_fence(first) {
        return None;
    }
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        // There has to be a line in between.
        if at > 0 && is_fence(line.strip_suffix('\n').unwrap_or(line)) {
            let header = rest[..at - 1].trim_end_matches('\r');
            return Some((header, &rest[at + line.len()..]));
        }
        at += line.len();
    }
    None
}

fn entries(header: &str) -> Option<Vec<Entry>> {
    let lines: Vec<&str> = header.lines().collect();
    let mut entries: Vec<Entry> = Vec::new();
    let mut at = 0;
    while let Some(line) = lines.get(at) {
        at += 1;
        if is_blank(line) {
            continue;
        }
        let (key, value) = named(line)?;
        // What belongs to it is further in. Only a list may start below the name.
        let is_inner = |line: &&&str| {
            line.trim().is_empty() || line.starts_with(' ') || is_item(line) && value.is_empty()
        };
        let inner = lines[at..].iter().take_while(is_inner).count();
        let inner = &lines[at..at + inner];
        at += inner.len();
        if entries.iter().any(|entry| entry.key == key) {
            return None;
        }
        entries.push(Entry {
            key,
            value: read_value(value, inner)?,
        });
    }
    (!entries.is_empty()).then_some(entries)
}

fn is_blank(line: &str) -> bool {
    let line = line.trim_start();
    line.is_empty() || line.starts_with('#')
}

fn is_item(line: &str) -> bool {
    line == "-" || line.starts_with("- ")
}

/// Splits a line without spaces before it into a name and what follows.
fn named(line: &str) -> Option<(String, &str)> {
    if line.starts_with([' ', '\t']) || is_item(line) {
        return None;
    }
    let end = if line.starts_with(['"', '\'']) {
        quoted(line)?.1
    } else {
        let ends = line.match_indices(':').map(|(at, _)| at);
        let is_end =
            |at: &usize| line[at + 1..].is_empty() || line[at + 1..].starts_with([' ', '\t']);
        ends.into_iter().find(is_end)?
    };
    let value = line[end..].trim_start().strip_prefix(':')?;
    Some((scalar(line[..end].trim_end())?, without_comment(value)))
}

fn without_comment(value: &str) -> &str {
    let mut quote = None;
    let mut before = ' ';
    for (at, c) in value.char_indices() {
        match quote {
            Some(open) if c == open && before != '\\' => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') && value[..at].trim().is_empty() => quote = Some(c),
            None if c == '#' && before.is_whitespace() => return value[..at].trim(),
            None => {}
        }
        before = c;
    }
    value.trim()
}

fn read_value(value: &str, inner: &[&str]) -> Option<String> {
    let has_inner = inner.iter().any(|line| !is_blank(line));
    if let Some(style) = value.strip_prefix(['|', '>']) {
        return block(value.starts_with('>'), style, inner);
    }
    if !has_inner {
        return match value.strip_prefix('[') {
            Some(list) => {
                let items = list.strip_suffix(']')?;
                if items.trim().is_empty() {
                    return Some(String::new());
                }
                if items.contains(['"', '\'', '[', '{']) {
                    let items: Option<Vec<_>> = quoted_items(items);
                    return Some(items?.join(", "));
                }
                let items: Option<Vec<_>> =
                    items.split(',').map(|item| scalar(item.trim())).collect();
                Some(items?.join(", "))
            }
            None => scalar(value),
        };
    }
    let inner: Vec<_> = inner
        .iter()
        .copied()
        .filter(|line| !is_blank(line))
        .collect();
    if !value.is_empty() {
        // The value goes on.
        let lines = [value].into_iter().chain(inner.into_iter().map(str::trim));
        return scalar(&lines.collect::<Vec<_>>().join(" "));
    }
    let depth = inner[0].len() - inner[0].trim_start().len();
    let lines: Option<Vec<&str>> = inner
        .iter()
        .map(|line| {
            line.get(depth..)
                .filter(|rest| line.trim_start().len() <= rest.len())
        })
        .collect();
    let lines = lines?;
    if lines.iter().all(|line| is_item(line)) {
        let items: Option<Vec<_>> = lines
            .iter()
            .map(|line| {
                let item = without_comment(&line[1..]);
                named(item).is_none().then(|| scalar(item)).flatten()
            })
            .collect();
        return Some(items?.join(", "));
    }
    // Names in it are shown as they are written.
    let lines: Option<Vec<_>> = lines
        .iter()
        .map(|line| {
            let (key, value) = named(line)?;
            let is_simple = !value.is_empty() && !value.starts_with(['|', '>', '[', '"', '\'']);
            (is_simple && scalar(value).is_some()).then(|| format!("{key}: {value}"))
        })
        .collect();
    Some(lines?.join("\n"))
}

fn quoted_items(items: &str) -> Option<Vec<String>> {
    let mut rest = items.trim();
    let mut found = Vec::new();
    while !rest.is_empty() {
        let end = if rest.starts_with(['"', '\'']) {
            quoted(rest)?.1
        } else {
            rest.find(',').unwrap_or(rest.len())
        };
        found.push(scalar(rest[..end].trim())?);
        rest = rest[end..].trim_start();
        if !rest.is_empty() {
            rest = rest.strip_prefix(',')?.trim_start();
        }
    }
    Some(found)
}

/// Text of several lines, which are joined if it is folded.
fn block(is_folded: bool, style: &str, inner: &[&str]) -> Option<String> {
    let (is_cut, is_kept) = match style.trim() {
        "" => (false, false),
        "-" => (true, false),
        "+" => (false, true),
        _ => return None,
    };
    let first = inner.iter().find(|line| !line.trim().is_empty());
    let depth = first.map_or(0, |line| line.len() - line.trim_start().len());
    let mut text = String::new();
    let mut is_after_text = false;
    for line in inner {
        let line = line.get(depth..).unwrap_or_default().trim_end_matches('\r');
        if is_folded && line.starts_with(' ') {
            return None;
        }
        if !text.is_empty() {
            text.push(if is_folded && is_after_text && !line.is_empty() {
                ' '
            } else {
                '\n'
            });
        }
        if is_folded && !line.is_empty() && text.ends_with("\n\n") {
            text.pop();
        }
        text.push_str(line);
        is_after_text = !line.is_empty();
    }
    let trimmed = text.trim_end_matches('\n').len();
    if is_kept {
        text.push('\n');
        return Some(text);
    }
    text.truncate(trimmed);
    if !is_cut && !text.is_empty() {
        text.push('\n');
    }
    Some(text)
}

/// Reads a text in quotes, and tells where it ends.
fn quoted(text: &str) -> Option<(String, usize)> {
    let mut letters = text.char_indices().peekable();
    let (_, quote) = letters.next()?;
    let mut value = String::new();
    while let Some((at, c)) = letters.next() {
        if c == quote {
            if quote == '\'' && letters.next_if(|(_, next)| *next == '\'').is_some() {
                value.push('\'');
                continue;
            }
            return Some((value, at + 1));
        }
        if c == '\\' && quote == '"' {
            value.push(match letters.next()?.1 {
                'n' => '\n',
                't' => '\t',
                other @ ('"' | '\\' | '/') => other,
                _ => return None,
            });
        } else {
            value.push(c);
        }
    }
    None
}

/// A single value, as JavaScript writes it.
fn scalar(text: &str) -> Option<String> {
    if text.starts_with(['"', '\'']) {
        let (value, end) = quoted(text)?;
        return (end == text.len()).then_some(value);
    }
    if text.starts_with([
        '[', ']', '{', '}', '&', '*', '!', '|', '>', '%', '@', '`', ',',
    ]) || text.contains(": ")
        || text.contains(" #")
        || text.starts_with("? ")
        || text.starts_with("- ")
        || text.ends_with(':')
    {
        return None;
    }
    Some(match text {
        "" | "~" | "null" | "Null" | "NULL" => "null".into(),
        "true" | "True" | "TRUE" => "true".into(),
        "false" | "False" | "FALSE" => "false".into(),
        _ => number(text).unwrap_or_else(|| text.into()),
    })
}

/// Numbers lose what they do not need, such as the last zero of `1.10`.
fn number(text: &str) -> Option<String> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let is_number = digits.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && digits.contains(|c: char| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.');
    let number: f64 = text.parse().ok().filter(|_| is_number)?;
    // JavaScript writes larger ones in another way.
    (number.abs() < 1e21).then(|| number.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(source: &str) -> (Vec<(String, String)>, &str) {
        let (entries, body) = front_matter(source);
        let entries = entries.into_iter().map(|entry| (entry.key, entry.value));
        (entries.collect(), body)
    }

    fn values(header: &str) -> Vec<String> {
        let source = format!("---\n{header}\n---\nBody");
        let (entries, body) = read(&source);
        assert_eq!(body == "Body", !entries.is_empty(), "{header}");
        entries.into_iter().map(|(_, value)| value).collect()
    }

    // These are the original's own.
    #[test]
    fn it_is_taken_from_the_text() {
        let source = "---\nname: release-beta\ndescription: Cut a beta release\nallowed-tools:\n  - Bash\n  - Read\n---\n# Release beta\n\nShip it.\n";
        let (entries, body) = read(source);
        let entry = |key: &str, value: &str| (key.to_owned(), value.to_owned());
        assert_eq!(
            entries,
            [
                entry("name", "release-beta"),
                entry("description", "Cut a beta release"),
                entry("allowed-tools", "Bash, Read"),
            ]
        );
        assert_eq!(body, "# Release beta\n\nShip it.\n");
        assert_eq!(
            values("metadata:\n  audience: maintainers\n  stable: true"),
            ["audience: maintainers\nstable: true"]
        );
    }

    #[test]
    fn what_is_no_header_stays_in_the_text() {
        for source in [
            "---\nname: [broken\n---\nBody\n",
            "---\nitem: &item value\nitems: [*item, *item]\n---\nBody\n",
            "Introduction\n\n---\n\nBody\n",
            "---\n---\nBody\n",
            "---\nno end: 1\n",
            "---\njust text\n---\n",
            "---\na: 1\na: 2\n---\n",
        ] {
            assert_eq!(read(source), (vec![], source));
        }
    }

    #[test]
    fn values_are_written_as_javascript_does() {
        assert_eq!(
            values("a: 1.10\nb: True\nc:\nd: 'it''s'\ne: \"a\\nb\" # why\nf: 2026-01-02\ng: 1.2.3"),
            ["1.1", "true", "null", "it's", "a\nb", "2026-01-02", "1.2.3"]
        );
        assert_eq!(values("a: [x, \"y, z\", 3]\nb: []"), ["x, y, z, 3", ""]);
        assert_eq!(
            values("a: >\n  one\n  two\n\n  three\nb: |-\n  one\n  two"),
            ["one two\nthree\n", "one\ntwo"]
        );
        assert_eq!(
            values("a: http://a.b/c\nlist:\n- x\n- y"),
            ["http://a.b/c", "x, y"]
        );
        assert_eq!(values("a: one\n  two"), ["one two"]);
    }
}
