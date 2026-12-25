//! The small picture of a project: where it can be in the project's folder, and which files will do.

use std::path::Path;

use crate::pictures::{big, little};

/// A larger file from the project's folder is passed over.
pub const LARGEST: usize = 32 * 1024;
/// The largest one that a user can choose.
const LARGEST_CHOSEN: usize = 512 * 1024;
const LONGEST_CHOSEN: u32 = 1024;

/// How deep below these folders to look.
pub const DEPTH: usize = 2;
/// Folders that usually have it, the best first.
pub const USUAL: [&str; 6] = ["public", "static", "priv/static", "assets", "images", "img"];
/// Folders with the parts of a large repository.
pub const PARTS: [&str; 2] = ["packages", "apps"];
/// Folders that are not looked into.
pub const PASSED_OVER: [&str; 15] = [
    ".git",
    "node_modules",
    "dist",
    "build",
    ".next",
    ".nuxt",
    ".output",
    "coverage",
    ".cache",
    "vendor",
    "src",
    "lib",
    "test",
    "tests",
    "__tests__",
];

/// Names, the best first. A `*` stands for anything. Phones cannot show every ICO, so those are last.
const NAMES: [&str; 20] = [
    "favicon.svg",
    "favicon.png",
    "favicon-*.svg",
    "favicon-*.png",
    "favico.svg",
    "favico.png",
    "icon.svg",
    "icon.png",
    "app-icon.svg",
    "app-icon.png",
    "apple-touch-icon.png",
    "apple-touch-icon-*.png",
    "icon-*.png",
    "android-chrome-*.png",
    "safari-pinned-tab.svg",
    "mstile-*.png",
    "logo.svg",
    "logo.png",
    "favicon.ico",
    "favico.ico",
];

const PNG: &str = "image/png";
const JPEG: &str = "image/jpeg";
const GIF: &str = "image/gif";
const WEBP: &str = "image/webp";
const ICO: &str = "image/x-icon";
const SVG: &str = "image/svg+xml";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IconError {
    #[error("Icon must be 512 KB or smaller")]
    TooLarge,
    #[error("Unsupported or invalid icon file")]
    Unknown,
    #[error("Icon must be a square image up to 1024×1024")]
    Shape,
}

/// The names in a folder that can be an icon, the best first.
pub fn best_first(names: &[String]) -> impl Iterator<Item = &String> {
    let fits = |pattern: &str, name: &str| match pattern.split_once('*') {
        None => name == pattern,
        Some((start, end)) => {
            let rest = name.strip_prefix(start);
            rest.is_some_and(|rest| rest.ends_with(end))
        }
    };
    let of = move |pattern| names.iter().filter(move |name| fits(pattern, name));
    NAMES.into_iter().flat_map(of)
}

/// A file from the project's folder. `None` if it is not a square picture.
pub fn found(path: &Path, bytes: Vec<u8>) -> Option<Icon> {
    // The bytes decide, because many files have the wrong ending.
    let mime = kind(&bytes).or_else(|| by_ending(path))?;
    let icon = without_ico(mime, bytes);
    let (width, height) = size(&icon)?;
    (width == height).then_some(icon)
}

/// A picture that the user chose.
pub fn chosen(bytes: Vec<u8>) -> Result<Icon, IconError> {
    if bytes.is_empty() || bytes.len() > LARGEST_CHOSEN {
        return Err(IconError::TooLarge);
    }
    let mime = kind(&bytes).filter(|mime| match *mime {
        GIF => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        ICO => bytes.len() >= 22,
        _ => true,
    });
    let icon = without_ico(mime.ok_or(IconError::Unknown)?, bytes);
    match size(&icon) {
        Some((width, height)) if width == height && (1..=LONGEST_CHOSEN).contains(&width) => {
            Ok(icon)
        }
        _ => Err(IconError::Shape),
    }
}

fn kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(PNG)
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some(JPEG)
    } else if bytes.starts_with(b"GIF") && bytes.len() >= 6 {
        Some(GIF)
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some(WEBP)
    } else {
        let is_ico = bytes.starts_with(&[0, 0, 1, 0]) && little(bytes, 4, 2)? > 0;
        is_ico.then_some(ICO)
    }
}

fn by_ending(path: &Path) -> Option<&'static str> {
    let ending = path.extension()?.to_str()?;
    match &*ending.to_ascii_lowercase() {
        "svg" => Some(SVG),
        "ico" => Some(ICO),
        "png" => Some(PNG),
        _ => None,
    }
}

/// Phones show a PNG but not an ICO, which often is only a wrapper for some.
fn without_ico(mime: &'static str, bytes: Vec<u8>) -> Icon {
    match largest_png(&bytes) {
        Some(png) if mime == ICO => Icon {
            mime: PNG,
            bytes: png.to_vec(),
        },
        _ => Icon { mime, bytes },
    }
}

fn largest_png(ico: &[u8]) -> Option<&[u8]> {
    if !ico.starts_with(&[0, 0, 1, 0]) {
        return None;
    }
    let count = little(ico, 4, 2)? as usize;
    let entries = ico.get(6..)?.as_chunks::<16>().0.iter().take(count);
    let mut best = None;
    for entry in entries {
        let width = match entry[0] {
            0 => 256,
            width => u32::from(width),
        };
        let (length, start) = (
            little(entry, 8, 4)? as usize,
            little(entry, 12, 4)? as usize,
        );
        let end = start.checked_add(length);
        let Some(picture) = end.and_then(|end| ico.get(start..end)) else {
            continue;
        };
        if kind(picture) == Some(PNG) && best.is_none_or(|(widest, _)| width > widest) {
            best = Some((width, picture));
        }
    }
    best.map(|(_, picture)| picture)
}

/// Width and height. ICO and SVG do not say it in one place, and are square nearly always.
fn size(icon: &Icon) -> Option<(u32, u32)> {
    let bytes = &*icon.bytes;
    match icon.mime {
        PNG if bytes.starts_with(b"\x89PNG") => Some((big(bytes, 16, 4)?, big(bytes, 20, 4)?)),
        GIF => Some((little(bytes, 6, 2)?, little(bytes, 8, 2)?)),
        JPEG => jpeg(bytes),
        WEBP => webp(bytes),
        ICO | SVG => Some((1, 1)),
        _ => None,
    }
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    while at + 8 < bytes.len() {
        if bytes[at] != 0xff {
            at += 1;
        } else if (0xc0..=0xc2).contains(&bytes[at + 1]) {
            return Some((big(bytes, at + 7, 2)?, big(bytes, at + 5, 2)?));
        } else {
            at += 2 + big(bytes, at + 2, 2)? as usize;
        }
    }
    None
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 {
        return None;
    }
    let low = |bits: u32| bits & 0x3fff;
    match &bytes[12..16] {
        b"VP8 " => Some((low(little(bytes, 26, 2)?), low(little(bytes, 28, 2)?))),
        b"VP8L" => {
            let bits = little(bytes, 21, 4)?;
            Some((low(bits) + 1, low(bits >> 14) + 1))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes
    }

    /// Each picture with the width that the list says.
    fn ico(pictures: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut bytes = vec![0, 0, 1, 0, pictures.len() as u8, 0];
        let mut start = 6 + 16 * pictures.len();
        for (width, picture) in pictures {
            bytes.extend([*width, *width, 0, 0, 1, 0, 32, 0]);
            bytes.extend((picture.len() as u32).to_le_bytes());
            bytes.extend((start as u32).to_le_bytes());
            start += picture.len();
        }
        bytes.extend(pictures.iter().flat_map(|(_, picture)| picture));
        bytes
    }

    #[test]
    fn the_best_name_comes_first() {
        let names = [
            "favicon.ico",
            "icon-9.png",
            "favicon-b.png",
            "favicon-a.png",
            "my-icon.png",
        ];
        let names = names.map(str::to_owned);
        let found: Vec<_> = best_first(&names).collect();
        assert_eq!(
            found,
            [
                "favicon-b.png",
                "favicon-a.png",
                "icon-9.png",
                "favicon.ico"
            ]
        );
    }

    #[test]
    fn the_bytes_say_what_a_file_is() {
        let found =
            |name: &str, bytes: Vec<u8>| found(Path::new(name), bytes).map(|icon| icon.mime);
        assert_eq!(found("a.ico", png(8, 8)), Some(PNG));
        assert_eq!(found("a.svg", b"<svg/>".to_vec()), Some(SVG));
        assert_eq!(found("a.png", b"text".to_vec()), None);
        assert_eq!(found("a.png", png(8, 9)), None);
    }

    #[test]
    fn the_largest_png_of_an_ico_is_taken() {
        let old = b"an older format".to_vec();
        let mixed = ico(&[(16, png(16, 16)), (0, png(256, 256)), (64, old.clone())]);
        assert_eq!(chosen(mixed).unwrap().bytes, png(256, 256));
        assert_eq!(chosen(ico(&[(16, old)])).unwrap().mime, ICO);
    }

    #[test]
    fn a_chosen_picture_is_small_and_square() {
        assert_eq!(chosen(vec![]), Err(IconError::TooLarge));
        assert_eq!(
            chosen(vec![0; LARGEST_CHOSEN + 1]),
            Err(IconError::TooLarge)
        );
        assert_eq!(chosen(b"<svg/>".to_vec()), Err(IconError::Unknown));
        assert_eq!(chosen(png(8, 9)), Err(IconError::Shape));
        assert_eq!(chosen(png(0, 0)), Err(IconError::Shape));
        assert_eq!(chosen(png(1025, 1025)), Err(IconError::Shape));
        assert!(chosen(png(1024, 1024)).is_ok());
    }

    #[test]
    fn reads_the_size_of_other_kinds() {
        let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x11\x08\0\x20\0\x20\x03\x01";
        assert_eq!(chosen(jpeg.to_vec()).unwrap().mime, JPEG);
        assert_eq!(chosen(b"GIF89a\x10\0\x10\0".to_vec()).unwrap().mime, GIF);
        assert_eq!(
            chosen(b"GIF88a\x10\0\x10\0".to_vec()),
            Err(IconError::Unknown)
        );
        let mut webp = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2f".to_vec();
        webp.extend((15 | (15 << 14) as u32).to_le_bytes());
        webp.resize(30, 0);
        assert_eq!(chosen(webp).unwrap().mime, WEBP);
    }
}
