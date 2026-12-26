//! Gets the icon of a website, or the picture that an address leads to, for a project.

use paseo_client::files::from_base64;
use url::Url;

use crate::web::{LoadError, Reply, fetch};

/// For a page as well as for an icon.
const LARGEST: usize = 512 * 1024;
const MOST_CANDIDATES: usize = 8;
/// What the daemon takes.
const SUPPORTED: [&str; 9] = [
    "image/png",
    "image/x-png",
    "image/jpeg",
    "image/jpg",
    "image/pjpeg",
    "image/gif",
    "image/webp",
    "image/x-icon",
    "image/vnd.microsoft.icon",
];

/// Loads what `address` leads to. If it is a page, that is one of the icons that the page names.
/// An error is for the user to read.
pub async fn website_icon(address: &str) -> Result<Vec<u8>, String> {
    find(address, async |url: &Url| {
        if url.scheme() == "data" {
            return written_out(url).ok_or(LoadError::Address);
        }
        fetch(url.as_str(), LARGEST).await
    })
    .await
}

/// Some pages have their icon in themselves.
fn written_out(url: &Url) -> Option<Reply> {
    let (kind, data) = url.path().split_once(";base64,")?;
    Some(Reply {
        status: 200,
        kind: kind.into(),
        bytes: from_base64(data).filter(|bytes| bytes.len() <= LARGEST),
    })
}

async fn find(
    address: &str,
    fetch: impl AsyncFn(&Url) -> Result<Reply, LoadError>,
) -> Result<Vec<u8>, String> {
    let url = read(address)?;
    let reply = fetch(&url).await;
    let (kind, bytes) = accept(reply)?;
    if !kind.contains("text/html") {
        return small(bytes);
    }
    let page = small(bytes)?;
    let mut problem = String::new();
    for candidate in candidates(&String::from_utf8_lossy(&page), &url) {
        match accept(fetch(&candidate).await).and_then(|(kind, bytes)| icon(&kind, bytes)) {
            Ok(icon) => return Ok(icon),
            Err(why) => problem = why,
        }
    }
    Err(problem)
}

fn read(address: &str) -> Result<Url, String> {
    let url = Url::parse(address.trim()).map_err(|_| "Enter a valid website or image URL")?;
    let signs_in = !url.username().is_empty() || url.password().is_some_and(|own| !own.is_empty());
    if !matches!(url.scheme(), "http" | "https") || signs_in {
        return Err("URL must use HTTP or HTTPS without credentials".into());
    }
    Ok(url)
}

/// The kind of file in small letters, and the file if it is small enough.
fn accept(reply: Result<Reply, LoadError>) -> Result<(String, Option<Vec<u8>>), String> {
    let reply = reply.map_err(|why| why.to_string())?;
    if (200..300).contains(&reply.status) {
        Ok((reply.kind.to_lowercase(), reply.bytes))
    } else {
        Err(format!("Download failed ({})", reply.status))
    }
}

fn small(bytes: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    bytes.ok_or_else(|| "Icon must be 512 KB or smaller".into())
}

fn icon(kind: &str, bytes: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let kind = kind.split(';').next().unwrap_or_default().trim();
    if kind.starts_with("image/") && !SUPPORTED.contains(&kind) {
        return Err("Unsupported icon format".into());
    }
    small(bytes)
}

/// The icons that a page names, and then where they were before pages did that. The daemon takes no
/// drawings, and the pictures in `.ico` files are often small, so these come last.
fn candidates(page: &str, url: &Url) -> Vec<Url> {
    let (mut first, mut last) = (vec![], vec![]);
    for link in links(page) {
        let part = |name| attribute(link, name).map(str::to_lowercase);
        let (kind, is_icon) = (
            part("type").unwrap_or_default(),
            part("rel").is_some_and(|rel| rel.contains("icon")),
        );
        let target = attribute(link, "href").filter(|_| is_icon && !kind.contains("svg"));
        let Some(target) = target.and_then(|target| url.join(target).ok()) else {
            continue;
        };
        let path = target.path().to_lowercase();
        if path.ends_with(".svg") {
            continue;
        }
        let is_old = matches!(&*kind, "image/x-icon" | "image/vnd.microsoft.icon");
        if is_old || path.ends_with(".ico") {
            last.push(target);
        } else {
            first.push(target);
        }
    }
    last.extend(url.join("/favicon.ico"));
    first.extend(last);
    first.truncate(MOST_CANDIDATES);
    first
}

const fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Where `word` starts in the text from here on, in letters of any size. `is_whole` tells whether
/// it has to be a word at its start and at its end.
fn find_word(text: &str, word: &str, from: usize, is_whole: (bool, bool)) -> Option<usize> {
    let bytes = text.as_bytes();
    let is_free = |at: Option<usize>| {
        let byte = at.and_then(|at| bytes.get(at));
        !byte.is_some_and(|byte| is_word(*byte))
    };
    let mut starts = from..(bytes.len() + 1).saturating_sub(word.len());
    starts.find(|at| {
        let end = at + word.len();
        bytes[*at..end].eq_ignore_ascii_case(word.as_bytes())
            && (!is_whole.0 || is_free(at.checked_sub(1)))
            && (!is_whole.1 || is_free(Some(end)))
    })
}

/// The tags in a page that name something that belongs to it.
fn links(page: &str) -> impl Iterator<Item = &str> {
    let mut rest = page;
    std::iter::from_fn(move || {
        let tag = &rest[find_word(rest, "<link", 0, (false, true))?..];
        let end = tag.find('>')?;
        rest = &tag[end..];
        Some(&tag[..end])
    })
}

/// Only what stands in quotation marks counts.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(at) = find_word(tag, name, from, (true, false)) {
        from = at + name.len();
        if let Some(value) = quoted(&tag[from..]) {
            return Some(value.trim()).filter(|value| !value.is_empty());
        }
    }
    None
}

fn quoted(after_name: &str) -> Option<&str> {
    let marks = ['"', '\''];
    let value = after_name.trim_start().strip_prefix('=')?.trim_start();
    let value = value.strip_prefix(marks)?;
    let end = value.find(marks)?;
    (end > 0).then(|| &value[..end])
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const IMAGE: [u8; 4] = [1, 2, 3, 4];

    fn reply(kind: &str, bytes: &[u8]) -> Reply {
        Reply {
            status: 200,
            kind: kind.into(),
            bytes: Some(bytes.into()),
        }
    }

    /// Runs the search, with this page at the address. Tells what was asked for after it.
    fn run(page: &str, answer: impl Fn(&str) -> Reply) -> (Result<Vec<u8>, String>, Vec<String>) {
        let asked = RefCell::new(vec![]);
        let found = find("https://example.com", async |url: &Url| {
            if url.as_str() == "https://example.com/" {
                return Ok(reply("text/html; charset=utf-8", page.as_bytes()));
            }
            asked.borrow_mut().push(url.path().to_owned());
            Ok(answer(url.as_str()))
        });
        (now(found), asked.into_inner())
    }

    /// Nothing waits here.
    fn now<T>(work: impl Future<Output = T>) -> T {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        match std::pin::pin!(work).poll(&mut context) {
            std::task::Poll::Ready(done) => done,
            std::task::Poll::Pending => panic!("it waits"),
        }
    }

    fn asked(page: &str, answer: impl Fn(&str) -> Reply) -> Vec<String> {
        let (found, asked) = run(page, answer);
        assert_eq!(found.as_deref(), Ok(&IMAGE[..]));
        asked
    }

    #[test]
    fn a_picture_is_taken_as_it_is() {
        let found = find("https://example.com/icon", async |_: &Url| {
            Ok(reply("application/octet-stream", &IMAGE))
        });
        assert_eq!(now(found).as_deref(), Ok(&IMAGE[..]));
    }

    #[test]
    fn small_icons_come_last_and_drawings_are_left_out() {
        let png = |_: &str| reply("image/png", &IMAGE);
        let page = r#"<LINK REL='shortcut icon' HREF="/brand.png">"#;
        assert_eq!(asked(page, png), ["/brand.png"]);
        let page = r#"<link rel="icon" type="image/x-icon" href="/favicon.ico">
            <link rel="icon" type="image/svg+xml" href="/favicon.svg?v=2">
            <link rel="stylesheet" href="/icon.css"><linked rel="icon" href="/no.png">
            <link rel="apple-touch-icon" data-x="" href="/apple-touch-icon.png">"#;
        assert_eq!(asked(page, png), ["/apple-touch-icon.png"]);
        assert_eq!(asked("Hello", png), ["/favicon.ico"]);
    }

    #[test]
    fn the_next_one_is_tried_if_one_is_missing_or_not_supported() {
        let page = r#"<link rel="icon" href="/custom.ico?v=1">
            <link rel="icon" href="/icon.avif"><link rel="icon" href="/missing.png">"#;
        let answer = |url: &str| match url {
            url if url.ends_with(".avif") => reply("image/avif", &IMAGE),
            url if url.ends_with(".png") => Reply {
                status: 404,
                ..reply("text/html", b"not found")
            },
            _ => reply("image/x-icon", &IMAGE),
        };
        let wanted = ["/icon.avif", "/missing.png", "/custom.ico"];
        assert_eq!(asked(page, answer), wanted);
    }

    #[test]
    fn it_says_why_there_is_no_icon() {
        let gone = |_: &str| Reply {
            status: 404,
            ..reply("text/plain", b"")
        };
        assert_eq!(run("", gone).0, Err("Download failed (404)".into()));
        let large = |_: &str| Reply {
            bytes: None,
            ..reply("image/png", b"")
        };
        let why = "Icon must be 512 KB or smaller";
        assert_eq!(run("", large).0, Err(why.into()));
        for (address, why) in [
            ("example", "Enter a valid website or image URL"),
            (
                "file:///etc/hosts",
                "URL must use HTTP or HTTPS without credentials",
            ),
            (
                "https://me@example.com",
                "URL must use HTTP or HTTPS without credentials",
            ),
        ] {
            let found = find(address, async |_: &Url| panic!("nothing is loaded"));
            assert_eq!(now(found), Err(why.into()));
        }
    }

    #[test]
    fn an_icon_in_the_page_itself_is_read() {
        let url = Url::parse("data:image/png;base64,AQIDBA==").unwrap();
        let reply = written_out(&url).unwrap();
        assert_eq!(
            (&*reply.kind, reply.bytes),
            ("image/png", Some(IMAGE.into()))
        );
    }

    #[test]
    fn attributes_are_found_as_words() {
        let tag = r#"<link xhref="a" href=b data-href = ' c ' href="d""#;
        assert_eq!(attribute(tag, "href"), Some("c"));
        assert_eq!(attribute(r#"<link rel="" "#, "rel"), None);
    }
}
