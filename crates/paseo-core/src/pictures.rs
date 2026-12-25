//! What the first bytes of a picture say about it, and whether it is small enough for a provider.

/// The longest side that providers take.
pub const LONGEST: u32 = 2000;
/// Base64 letters that they take, a little below their limit of 5 MB.
pub const LARGEST: usize = 4_718_592;
/// Base64 letters that this daemon reads at all.
const LARGEST_SOURCE: usize = 64 * 1024 * 1024;
/// More would take too much memory to open.
const MOST_PIXELS: u64 = 50_000_000;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// Clients may name the wrong kind, so the bytes decide. `None` for others, such as SVG.
pub fn mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(PNG) {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else {
        is_webp(bytes).then_some("image/webp")
    }
}

fn is_webp(bytes: &[u8]) -> bool {
    bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
}

/// Width and height.
fn size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(b"BM") {
        return bmp(bytes).filter(|(width, height)| *width > 0 && *height > 0);
    }
    let found = match mime(bytes)? {
        "image/png" => (big(bytes, 16, 4)?, big(bytes, 20, 4)?),
        "image/gif" => (little(bytes, 6, 2)?, little(bytes, 8, 2)?),
        "image/jpeg" => jpeg(bytes)?,
        _ => webp(bytes)?,
    };
    (found.0 > 0 && found.1 > 0).then_some(found)
}

pub(crate) fn big(bytes: &[u8], at: usize, length: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + length)?;
    let add = |sum: u32, byte: &u8| sum << 8 | u32::from(*byte);
    Some(bytes.iter().fold(0, add))
}

pub(crate) fn little(bytes: &[u8], at: usize, length: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + length)?;
    let add = |sum: u32, byte: &u8| sum << 8 | u32::from(*byte);
    Some(bytes.iter().rev().fold(0, add))
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        let marker = *bytes.get(at + 1)?;
        if marker == 0xff {
            at += 1;
            continue;
        }
        // These hold the size, except for three that share the numbers.
        if matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return Some((big(bytes, at + 7, 2)?, big(bytes, at + 5, 2)?));
        }
        let length = big(bytes, at + 2, 2).filter(|&length| length >= 2)?;
        at += 2 + usize::try_from(length).ok()?;
    }
}

fn bmp(bytes: &[u8]) -> Option<(u32, u32)> {
    // The oldest kind has a short header with short numbers.
    if little(bytes, 14, 4)? == 12 {
        return Some((little(bytes, 18, 2)?, little(bytes, 20, 2)?));
    }
    // A negative height means that the first line is at the top.
    let side = |at| Some(little(bytes, at, 4)?.cast_signed().unsigned_abs());
    Some((side(18)?, side(22)?))
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 12;
    loop {
        let data = at + 8;
        match bytes.get(at..at + 4)? {
            b"VP8 " => {
                let starts = bytes.get(data + 3..data + 6)? == b"\x9d\x01\x2a";
                let side = |at| Some(little(bytes, at, 2)? & 0x3fff);
                return starts.then_some((side(data + 6)?, side(data + 8)?));
            }
            b"VP8L" => {
                let sides = little(bytes, data + 1, 4).filter(|_| bytes[data] == 0x2f)?;
                return Some(((sides & 0x3fff) + 1, (sides >> 14 & 0x3fff) + 1));
            }
            b"VP8X" => {
                return Some((
                    little(bytes, data + 4, 3)? + 1,
                    little(bytes, data + 7, 3)? + 1,
                ));
            }
            _ => {
                let length = usize::try_from(little(bytes, at + 4, 4)?).ok()?;
                at = data.checked_add(length)?.checked_add(length % 2)?;
            }
        }
    }
}

/// What has to happen before a provider gets a picture.
#[derive(Debug, PartialEq, Eq)]
pub enum Fit {
    AsItIs,
    TooLarge { width: u32, height: u32 },
}

/// How long some bytes are in base64.
pub fn letters(bytes: usize) -> usize {
    bytes.div_ceil(3) * 4
}

/// Whether a picture has to become smaller, or why no provider can get it. `named` is the kind
/// that the client says.
pub fn fit(bytes: &[u8], named: &str) -> Result<Fit, String> {
    let letters = letters(bytes.len());
    let refused = |why: String| Err(format!("Image attachment rejected: {why}"));
    if letters > LARGEST_SOURCE {
        let limit = format!("over the {LARGEST_SOURCE} byte ceiling");
        return refused(format!("its encoded payload is {letters} bytes, {limit}"));
    }
    let kind = mime(bytes).unwrap_or(named);
    let size = size(bytes);
    let is_too_long = size.filter(|(width, height)| *width.max(height) > LONGEST);
    if is_too_long.is_none() && letters <= LARGEST {
        return Ok(Fit::AsItIs);
    }
    if kind == "image/gif" || kind == "image/svg+xml" || moves(bytes) {
        return refused(match is_too_long {
            Some((width, height)) => format!(
                "it is {width}x{height}, over the {LONGEST}px limit, and an animated or vector \
                 image cannot be resized without changing what it is"
            ),
            None => format!(
                "its encoded payload is {letters} bytes, over the provider's byte budget, and an \
                 animated or vector image cannot be re-encoded without changing what it is"
            ),
        });
    }
    match size {
        None => refused(format!(
            "its encoded payload is over the provider's byte budget and its container ({kind}) is \
             not one this daemon can resize"
        )),
        Some((width, height)) if u64::from(width) * u64::from(height) > MOST_PIXELS => {
            refused(format!(
                "it declares {width}x{height} pixels, over the {MOST_PIXELS} pixel decode ceiling"
            ))
        }
        Some((width, height)) => Ok(Fit::TooLarge { width, height }),
    }
}

/// Whether a WebP has more than one frame.
fn moves(bytes: &[u8]) -> bool {
    is_webp(bytes)
        && bytes.get(12..16) == Some(b"VP8X")
        && bytes.get(20).is_some_and(|flags| flags & 2 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let start = [PNG, b"\0\0\0\rIHDR"].concat();
        [&start[..], &width.to_be_bytes(), &height.to_be_bytes()].concat()
    }

    #[test]
    fn the_bytes_say_what_and_how_large_a_picture_is() {
        let gif = b"GIF89a\x02\x01\x03\0";
        let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc2\0\x11\x08\x01\x02\x03\x04";
        let extended = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\xe7\x03\0\xc7\0\0";
        let lossless = b"RIFF\0\0\0\0WEBPABCD\x01\0\0\0..VP8L\0\0\0\0\x2f\x63\xc0\x0c\0";
        let lossy = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0...\x9d\x01\x2a\x0a\0\x14\0";
        for (bytes, kind, sides) in [
            (&png(640, 480)[..], "image/png", (640, 480)),
            (gif, "image/gif", (258, 3)),
            (jpeg, "image/jpeg", (772, 258)),
            (extended, "image/webp", (1000, 200)),
            (lossless, "image/webp", (100, 52)),
            (lossy, "image/webp", (10, 20)),
        ] {
            assert_eq!((mime(bytes), size(bytes)), (Some(kind), Some(sides)));
            for end in 0..bytes.len() {
                size(&bytes[..end]);
            }
        }
        assert_eq!((mime(b"<svg/>"), size(b"<svg/>")), (None, None));
    }

    #[test]
    fn large_pictures_become_smaller_if_they_can() {
        assert_eq!(fit(&png(2000, 1), ""), Ok(Fit::AsItIs));
        let too_large = |width, height| Ok(Fit::TooLarge { width, height });
        assert_eq!(fit(&png(1, 2001), ""), too_large(1, 2001));
        assert!(fit(&png(9000, 9000), "").unwrap_err().contains("50000000"));
        let long = |start: &[u8]| [start, &vec![0; LARGEST]].concat();
        assert_eq!(fit(&long(&png(1, 1)), ""), too_large(1, 1));
        for start in [&b"GIF89a\x02\x01\x03\0"[..], b"<svg/>"] {
            let refused = fit(&long(start), "image/svg+xml").unwrap_err();
            assert!(refused.contains("animated or vector"));
        }
        let mut bmp = b"BM".to_vec();
        bmp.extend(
            [
                [0; 12],
                [40, 0, 0, 0, 0xc4, 9, 0, 0, 0xff, 0xff, 0xff, 0xff],
            ]
            .concat(),
        );
        assert_eq!(fit(&bmp, "image/bmp"), too_large(2500, 1));
        assert!(fit(&long(b"?"), "image/x").unwrap_err().contains("image/x"));
        assert_eq!(fit(b"<svg/>", "image/svg+xml"), Ok(Fit::AsItIs));
        let still = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\x10\0\0\0\xe7\x33\0\xc7\0\0";
        let mut moving = still.to_vec();
        moving[20] |= 2;
        assert!(matches!(fit(still, ""), Ok(Fit::TooLarge { .. })));
        assert!(fit(&moving, "").is_err());
    }
}
