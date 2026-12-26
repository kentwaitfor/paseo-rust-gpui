//! What somebody may type instead of searching for a repository.

use url::Url;

/// Where a repository is, as its address says it.
#[derive(Debug, PartialEq, Eq)]
struct Place {
    host: String,
    path: String,
}

/// The name of the repository behind a whole address: with its owner if it is on GitHub. `None` if
/// this is no such address.
pub(super) fn name(address: &str) -> Option<String> {
    let Place { host, path } = place(address)?;
    let is_github = matches!(&*host, "github.com" | "ssh.github.com");
    let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    Some(match parts[..] {
        [owner, name] if is_github => format!("{owner}/{name}"),
        _ => {
            let name = super::folders::name(&path);
            name.strip_suffix(".git").unwrap_or(name).to_owned()
        }
    })
}

fn place(address: &str) -> Option<Place> {
    let address = address.trim();
    if !address.contains("://")
        && let Some(place) = short(address)
    {
        return place;
    }
    let url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "https" | "http" | "ssh") {
        return None;
    }
    let host = clean_host(url.host_str()?);
    let path = clean_path(&decode(url.path())?)?;
    // Whoever read the address has checked an IPv6 one.
    (host.starts_with('[') || is_host(&host)).then_some(Place { host, path })
}

/// `git@github.com:owner/name.git`. The outer `None` means that it is not in this form.
fn short(address: &str) -> Option<Option<Place>> {
    let (user, rest) = address.split_once('@')?;
    let (host, path) = rest.split_once(':')?;
    if user.is_empty() || host.is_empty() || path.is_empty() {
        return None;
    }
    let host = clean_host(host);
    let place = clean_path(path).filter(|_| is_host(&host));
    Some(place.map(|path| Place { host, path }))
}

fn clean_host(host: &str) -> String {
    host.trim().trim_end_matches('.').to_lowercase()
}

fn clean_path(path: &str) -> Option<String> {
    let path = path.trim().trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    (!path.is_empty()).then(|| path.to_owned())
}

fn is_host(host: &str) -> bool {
    let is_letter = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let (Some(first), Some(last)) = (host.bytes().next(), host.bytes().last()) else {
        return false;
    };
    let is_inside = |byte| is_letter(byte) || b"._-".contains(&byte);
    is_letter(first) && is_letter(last) && host.bytes().all(is_inside)
}

/// `None` if the percent signs in it stand for no text.
fn decode(path: &str) -> Option<String> {
    let mut parts = path.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let digits = part.get(..2)?;
        let is_hex = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
        bytes.push(u8::from_str_radix(digits, 16).ok().filter(|_| is_hex)?);
        bytes.extend(&part.as_bytes()[2..]);
    }
    String::from_utf8(bytes).ok()
}
