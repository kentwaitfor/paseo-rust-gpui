//! Links to files, in the ways in which agents write them.

use url::Url;

use crate::characters::{is_space, trim};

/// The endings of file names that need no folder before them to be taken for a file.
#[rustfmt::skip]
const EXTENSIONS: [&str; 56] = [
    "astro", "bash", "c", "cc", "cjs", "cpp", "cs", "css", "csv", "cts", "cxx", "env", "fish", "go", "gql", "gradle",
    "graphql", "h", "hpp", "htm", "html", "ini", "java", "js", "json", "jsonc", "jsx", "kt", "kts", "less", "lock",
    "lua", "md", "mdx", "mjs", "mts", "php", "proto", "py", "rb", "rs", "sass", "scss", "sh", "sql", "svelte",
    "swift", "toml", "ts", "tsx", "txt", "vue", "xml", "yaml", "yml",
    "zsh",
];

pub fn is_known_extension(extension: &str) -> bool {
    EXTENSIONS
        .iter()
        .any(|known| known.eq_ignore_ascii_case(extension))
}

/// The lines that a link points to. The original keeps an end without a start in no case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub start: Option<u64>,
    pub end: Option<u64>,
}

impl Lines {
    /// None if there can't be such lines.
    fn new(start: &str, end: Option<&str>) -> Option<Self> {
        let number = |digits: &str| digits.parse().unwrap_or(u64::MAX);
        let (start, end) = (number(start), end.map(number));
        (start > 0 && end.is_none_or(|end| end >= start)).then_some(Self {
            start: Some(start),
            end,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTarget {
    /// As it was written.
    pub raw: String,
    pub path: String,
    pub lines: Lines,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// Not for Paseo to open.
    External,
    File(FileTarget),
    /// A bare name that may be a file in any folder of the workspace.
    MaybeFile(FileTarget),
}

/// Where a link was found.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context<'a> {
    pub workspace: Option<&'a str>,
    /// The folder of the document that has the link.
    pub folder: Option<&'a str>,
    /// Someone wrote it as a link. Other text has to look like a path.
    pub is_written_link: bool,
    /// It is the address of a link, in which `%20` stands for a space.
    pub is_address: bool,
}

pub(super) fn starts_with_drive(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic())
}

fn is_drive(part: &str) -> bool {
    matches!(part.as_bytes(), [letter, b':'] if letter.is_ascii_alphabetic())
}

pub fn is_absolute(path: &str) -> bool {
    path.starts_with('/') || path.starts_with("\\\\") || starts_with_drive(path)
}

pub(super) fn is_in_home(path: &str) -> bool {
    path == "~" || path.starts_with("~/") || path.starts_with("~\\")
}

/// Replaces `%20` and the like. A text with an error in it stays as it is.
pub(super) fn unescape(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        if *first != b'%' {
            bytes.push(*first);
            rest = after;
            continue;
        }
        let digits = after
            .get(..2)
            .filter(|digits| digits.iter().all(u8::is_ascii_hexdigit));
        let Some(byte) =
            digits.and_then(|digits| u8::from_str_radix(str::from_utf8(digits).ok()?, 16).ok())
        else {
            return text.to_owned();
        };
        bytes.push(byte);
        rest = &after[2..];
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

/// Takes one quote away at each end, and makes slashes of backslashes.
fn clean(path: &str) -> Option<String> {
    const QUOTES: [char; 3] = ['\'', '"', '`'];
    let path = trim(path);
    let path = path.strip_prefix(QUOTES).unwrap_or(path);
    let path = path.strip_suffix(QUOTES).unwrap_or(path);
    (!path.is_empty()).then(|| path.replace('\\', "/"))
}

/// Also makes one slash of several.
pub(super) fn clean_folder(path: &str) -> Option<String> {
    let mut path = clean(path)?;
    let mut last = ' ';
    path.retain(|c| {
        let is_kept = c != '/' || last != '/';
        last = c;
        is_kept
    });
    Some(path)
}

/// Reads digits, and what is after them.
fn digits(text: &str) -> Option<(&str, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    (end > 0).then(|| text.split_at(end))
}

/// Reads a place in a file, `12` or `12:3`. The column is not used.
fn line_number(text: &str, separator: char) -> Option<(&str, &str)> {
    let (line, rest) = digits(text)?;
    let after = rest
        .strip_prefix(separator)
        .and_then(digits)
        .map_or(rest, |(_, after)| after);
    Some((line, after))
}

/// Reads `12`, `12:3` or `12-14`, up to the end of the text.
fn line_range(text: &str, separator: char) -> Option<(&str, Option<&str>)> {
    let (start, rest) = line_number(text, separator)?;
    if rest.is_empty() {
        return Some((start, None));
    }
    let (end, rest) = line_number(rest.strip_prefix('-')?, separator)?;
    rest.is_empty().then_some((start, Some(end)))
}

type Suffix<'t> = (&'t str, &'t str, Option<&'t str>);

/// The first place at which a text can be split into a path and its lines.
fn split_at_each<'t>(
    text: &'t str,
    starts: impl Fn(char) -> bool,
    suffix: impl Fn(&'t str) -> Option<(&'t str, Option<&'t str>)>,
) -> Option<Suffix<'t>> {
    let is_line_end = |c| matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let end = text.find(is_line_end).unwrap_or(text.len());
    let mut places = text
        .char_indices()
        .skip(1)
        .filter(|&(index, c)| index <= end && starts(c));
    places.find_map(|(index, _)| {
        suffix(&text[index..]).map(|(start, end)| (&text[..index], start, end))
    })
}

fn word_suffix(text: &str) -> Option<(&str, Option<&str>)> {
    let text = text.trim_start_matches(is_space);
    let word = text
        .get(..4)
        .filter(|word| word.eq_ignore_ascii_case("line"))?;
    let text = &text[word.len()..];
    let text = text.strip_prefix(['s', 'S']).unwrap_or(text);
    let number = text.trim_start_matches(is_space);
    let (start, rest) = digits(number).filter(|_| number.len() < text.len())?;
    if rest.is_empty() {
        return Some((start, None));
    }
    let (end, rest) = digits(rest.strip_prefix('-')?)?;
    rest.is_empty().then_some((start, Some(end)))
}

/// Reads a path with lines after it: `a.rs:12`, `a.rs:12:3`, `a.rs:12-14`, `a.rs(12,3)` or `a.rs line 12`.
fn path_with_lines(text: &str) -> Option<(String, Lines)> {
    let text = trim(text);
    let (path, start, end) = split_at_each(text, |c| c == ':', |rest| line_range(&rest[1..], ':'))
        .or_else(|| {
            split_at_each(
                text,
                |c| c == '(',
                |rest| line_range(rest[1..].strip_suffix(')')?, ','),
            )
        })
        .or_else(|| split_at_each(text, is_space, word_suffix))?;
    if trim(path).is_empty() || path.contains("://") {
        return None;
    }
    let path = clean(path)?;
    Some((path, Lines::new(start, end)?))
}

/// Reads what is after the `#` of a link: `L12`, `L12-L14` or `L12C3-14C5`. Anything else is not about lines.
fn fragment_lines(fragment: &str) -> Option<Lines> {
    fn line(text: &str) -> Option<(&str, &str)> {
        let (line, rest) = digits(text)?;
        let after = rest
            .strip_prefix(['C', 'c'])
            .and_then(digits)
            .map_or(rest, |(_, after)| after);
        Some((line, after))
    }
    fn range(fragment: &str) -> Option<(&str, Option<&str>)> {
        let (start, rest) = line(fragment.strip_prefix(['L', 'l'])?)?;
        if rest.is_empty() {
            return Some((start, None));
        }
        let end = rest.strip_prefix('-')?;
        let (end, rest) = line(end.strip_prefix(['L', 'l']).unwrap_or(end))?;
        rest.is_empty().then_some((start, Some(end)))
    }
    match range(fragment.strip_prefix('#').unwrap_or(fragment)) {
        Some((start, end)) => Lines::new(start, end),
        None => Some(Lines::default()),
    }
}

/// Splits a path from its fragment. The `#` stays with the fragment.
fn split_fragment(text: &str) -> (&str, &str) {
    text.split_at(text.find('#').unwrap_or(text.len()))
}

fn url_fragment(url: &Url) -> String {
    url.fragment()
        .map(|fragment| format!("#{fragment}"))
        .unwrap_or_default()
}

pub(super) fn file_url(value: &str) -> Option<FileTarget> {
    let url = Url::parse(trim(value))
        .ok()
        .filter(|url| url.scheme() == "file")?;
    let path = unescape(url.path()).replace('\\', "/");
    let path = match path
        .strip_prefix('/')
        .filter(|path| path.as_bytes().get(2) == Some(&b'/'))
    {
        Some(windows) if starts_with_drive(windows) => windows.to_owned(),
        _ => path,
    };
    let lines = fragment_lines(&url_fragment(&url))?;
    (!path.is_empty()).then(|| FileTarget {
        raw: value.to_owned(),
        path,
        lines,
    })
}

/// The scheme of an address with its colon, if it starts with one.
fn scheme(value: &str) -> Option<&str> {
    let end = value.find(|c: char| !(c.is_ascii_alphanumeric() || "+.-".contains(c)))?;
    let is_scheme =
        value.starts_with(|c: char| c.is_ascii_alphabetic()) && value[end..].starts_with(':');
    is_scheme.then(|| &value[..=end])
}

/// Schemes that Paseo opens in no case, and schemes with nothing but a number after them, which could be a line.
#[rustfmt::skip]
const EXTERNAL_SCHEMES: [&str; 24] = [
    "javascript:", "vbscript:", "data:", "blob:", "about:", "file:", "smb:", "afp:", "nfs:", "ms-msdt:",
    "search-ms:", "ms-appinstaller:", "mhtml:", "intent:", "content:", "android-app:",
    "tel:", "sms:", "mailto:", "callto:", "facetime:", "facetime-audio:", "geo:", "urn:",
];

pub fn is_external(value: &str) -> bool {
    if value.contains("://") {
        return !value
            .get(..7)
            .is_some_and(|start| start.eq_ignore_ascii_case("file://"));
    }
    let Some(scheme) = scheme(value) else {
        return false;
    };
    EXTERNAL_SCHEMES
        .iter()
        .any(|external| external.eq_ignore_ascii_case(scheme))
        || path_with_lines(value).is_none() && !starts_with_drive(value)
}

/// Says what a link opens, or None if it is no link.
pub fn classify(value: &str, context: Context) -> Option<Link> {
    let text = trim(value);
    if text.is_empty() {
        return None;
    }
    if let Some(target) = sandbox_file(text, context) {
        return Some(Link::File(target));
    }
    if is_external(text) {
        return Some(Link::External);
    }
    if !context.is_written_link && text.contains(is_space) {
        return None;
    }
    let target = parse(text, context)?;
    let is_bare = !context.is_written_link && is_bare_name(text, &target, context);
    Some(if is_bare {
        Link::MaybeFile(target)
    } else {
        Link::File(target)
    })
}

/// Codex writes `sandbox:/path` for files that it saw in its sandbox.
fn sandbox_file(text: &str, context: Context) -> Option<FileTarget> {
    let scheme = text
        .get(..8)
        .filter(|scheme| scheme.eq_ignore_ascii_case("sandbox:"))?;
    let path = &text[scheme.len()..];
    let is_path = path.starts_with('/') && !path.starts_with("//");
    if !is_path || path.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    parse(
        path,
        Context {
            is_written_link: true,
            ..context
        },
    )
}

/// Reads a link to a file.
pub fn parse(value: &str, context: Context) -> Option<FileTarget> {
    if let Some(target) = file_url(value) {
        return Some(target);
    }
    let mut text = trim(value);
    if starts_with_drive(trim(context.workspace.unwrap_or_default()))
        && let Some(path) = text
            .strip_prefix('/')
            .filter(|path| starts_with_drive(path))
    {
        text = path;
    }
    if text.is_empty() || is_external(text) {
        return None;
    }
    let decode = |path: &str| {
        if context.is_address {
            unescape(path)
        } else {
            path.to_owned()
        }
    };
    let target = |path: String, lines: Lines| FileTarget {
        raw: value.to_owned(),
        path,
        lines,
    };

    if let Some((path, lines)) = path_with_lines(text)
        && let Some(path) = clean(&decode(&path)).filter(|path| is_absolute(path))
    {
        return Some(target(path, lines));
    }
    if let Some(found) = windows_file(text, decode) {
        return Some(FileTarget {
            raw: value.to_owned(),
            ..found
        });
    }
    if let Some((path, lines)) = file_in_folder(text, context) {
        return Some(FileTarget {
            raw: text.to_owned(),
            path,
            lines,
        });
    }
    if !is_absolute(text) {
        return None;
    }
    let (path, fragment) = if context.is_address {
        // This also resolves `..` in the path.
        let is_slash = |c| matches!(c, '/' | '\\');
        let rest = text.trim_start_matches(is_slash);
        // A browser takes any number of slashes for the start of a host, but this library takes only two.
        let text = if text.len() - rest.len() > 2 {
            format!("//{rest}")
        } else {
            text.to_owned()
        };
        let url = Url::parse("http://paseo.invalid").ok()?.join(&text).ok()?;
        (unescape(url.path()), url_fragment(&url))
    } else {
        let (path, fragment) = split_fragment(text);
        (path.to_owned(), fragment.to_owned())
    };
    let path = clean(&path).filter(|path| is_absolute(path))?;
    Some(target(path, fragment_lines(&fragment)?))
}

fn windows_file(text: &str, decode: impl Fn(&str) -> String) -> Option<FileTarget> {
    let (path, fragment) = split_fragment(text);
    if !starts_with_drive(text) || text.contains('?') || fragment == "#" {
        return None;
    }
    let path = clean(&decode(path))?;
    Some(FileTarget {
        raw: String::new(),
        path,
        lines: fragment_lines(fragment)?,
    })
}

/// Reads a path that starts in the home folder, in the folder of the document, or in the workspace.
fn file_in_folder(text: &str, context: Context) -> Option<(String, Lines)> {
    let workspace = context.workspace.unwrap_or_default();
    let is_windows = starts_with_drive(workspace) || starts_with_two_slashes(workspace);
    if !context.is_written_link && is_windows && starts_with_variable(text) {
        return None;
    }
    let (path, lines) = local_path(text, context).filter(|(path, _)| !is_absolute(path))?;
    if is_in_home(&path) {
        return Some((path, lines));
    }
    if context.is_written_link
        && let Some(folder) = context.folder.and_then(clean_folder)
    {
        return Some((resolve_in_document(&path, &folder), lines));
    }
    let workspace = context.workspace.and_then(clean_folder)?;
    Some((resolve_in_workspace(&path, &workspace)?, lines))
}

fn starts_with_two_slashes(path: &str) -> bool {
    matches!(path.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..])
}

/// Whether it starts with a variable of the Windows shell, such as `%TEMP%\`.
fn starts_with_variable(text: &str) -> bool {
    text.strip_prefix('%')
        .and_then(|rest| rest.split_once('%'))
        .is_some_and(|(name, rest)| {
            !name.is_empty() && !name.contains(['/', '\\']) && rest.starts_with(['/', '\\'])
        })
}

fn local_path(text: &str, context: Context) -> Option<(String, Lines)> {
    let text = clean(text).filter(|text| !text.contains('?'))?;
    let decode = |path: &str| {
        if context.is_address {
            unescape(path)
        } else {
            path.to_owned()
        }
    };
    let (path, fragment) = split_fragment(&text);
    let fragment = fragment_lines(fragment)?;
    // The lines come first, because a `%3A` belongs to the name.
    if let Some((path, lines)) = path_with_lines(path) {
        let path = decode(&path);
        return (context.is_written_link || is_plausible(&path)).then_some((path, lines));
    }
    if path.is_empty() || path.contains(':') {
        return None;
    }
    let path = decode(path);
    let is_link = context.is_written_link
        || is_plausible(
            path_with_lines(&path)
                .as_ref()
                .map_or(&path, |(path, _)| path),
        );
    is_link.then_some((path, fragment))
}

fn is_bare_name(text: &str, target: &FileTarget, context: Context) -> bool {
    context
        .workspace
        .and_then(clean_folder)
        .is_some_and(|workspace| is_in_folder(&target.path, &workspace))
        && local_path(text, context).is_some_and(|(path, _)| !path.contains('/'))
}

fn is_in_folder(path: &str, folder: &str) -> bool {
    let for_comparison = |path: &str| {
        let has_drive =
            path.as_bytes().get(1) == Some(&b':') && path.as_bytes()[0].is_ascii_alphabetic();
        if has_drive {
            path.to_lowercase()
        } else {
            path.to_owned()
        }
    };
    let path = for_comparison(path);
    let folder = for_comparison(folder.trim_end_matches('/'));
    // Nothing is left of the root.
    path.strip_prefix(&folder).is_some_and(|rest| {
        if folder.is_empty() {
            rest.starts_with('/')
        } else {
            rest.is_empty() || rest.starts_with('/')
        }
    })
}

/// Whether a text looks like the name of a file.
pub fn looks_like_file(text: &str) -> bool {
    let Some(text) = clean(text) else {
        return false;
    };
    if text.contains(is_space) || text.contains('?') || text.contains("://") {
        return false;
    }
    let (path, fragment) = split_fragment(&text);
    if fragment_lines(fragment).is_none() {
        return false;
    }
    match path_with_lines(path) {
        Some((path, _)) => is_plausible(&path),
        None => !path.contains(':') && is_plausible(path),
    }
}

fn is_plausible(path: &str) -> bool {
    let Some(path) = clean(path) else {
        return false;
    };
    if is_absolute(&path)
        || ["./", "../", "~/"]
            .iter()
            .any(|start| path.starts_with(start))
    {
        return true;
    }
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let Some(first) = parts.next() else {
        return false;
    };
    match parts.next_back() {
        Some(last) => !is_domain(first) && is_file_name(last),
        None => is_file_name(first),
    }
}

fn is_file_name(name: &str) -> bool {
    name.starts_with('.') && name.len() > 1
        || name
            .rsplit_once('.')
            .is_some_and(|(_, extension)| is_known_extension(extension))
}

fn is_domain(part: &str) -> bool {
    let is_label = |label: &str| {
        !label.is_empty()
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    part.contains('.') && part.split('.').all(is_label)
}

fn resolve_in_document(path: &str, folder: &str) -> String {
    let is_from_root = folder.starts_with('/');
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in path.split('/') {
        let last = parts.last().copied().unwrap_or_default();
        match part {
            "" | "." => {}
            ".." if !last.is_empty() && last != "~" && last != ".." && !is_drive(last) => {
                parts.pop();
            }
            ".." if is_from_root || is_drive(last) => {}
            _ => parts.push(part),
        }
    }
    let resolved = format!("{}{}", if is_from_root { "/" } else { "" }, parts.join("/"));
    if is_drive(&resolved) {
        resolved + "/"
    } else {
        resolved
    }
}

/// None if the path leads out of the workspace.
fn resolve_in_workspace(path: &str, workspace: &str) -> Option<String> {
    let path = clean(path).filter(|path| !is_absolute(path))?;
    let mut parts = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    let root = workspace.trim_end_matches('/');
    Some(match parts.is_empty() {
        true if root.is_empty() => "/".to_owned(),
        true => root.to_owned(),
        false => format!("{root}/{}", parts.join("/")),
    })
}
