//! What the first bytes of a picture say about it, and whether a provider takes it.

/// The longest side that providers take.
const LONGEST: u32 = 2000;
/// Base64 letters that they take, a little below their limit of 5 MB.
const LARGEST: usize = 4_718_592;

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
    let found = match mime(bytes)? {
        "image/png" => (big(bytes, 16, 4)?, big(bytes, 20, 4)?),
        "image/gif" => (little(bytes, 6, 2)?, little(bytes, 8, 2)?),
        "image/jpeg" => jpeg(bytes)?,
        _ => webp(bytes)?,
    };
    (found.0 > 0 && found.1 > 0).then_some(found)
}

fn big(bytes: &[u8], at: usize, length: usize) -> Option<u32> {
    let bytes = bytes.get(at..at + length)?;
    let add = |sum: u32, byte: &u8| sum << 8 | u32::from(*byte);
    Some(bytes.iter().fold(0, add))
}

fn little(bytes: &[u8], at: usize, length: usize) -> Option<u32> {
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

/// Why a provider would refuse a picture, or `None` if it takes it. `letters` is its length in
/// base64.
pub fn refusal(bytes: &[u8], letters: usize) -> Option<String> {
    let why = match size(bytes) {
        Some((width, height)) if width.max(height) > LONGEST => {
            format!("it is {width}x{height}, over the {LONGEST}px limit")
        }
        _ if letters > LARGEST => {
            format!("its encoded payload is {letters} bytes, over the provider's byte budget")
        }
        _ => return None,
    };
    Some(format!(
        "Image attachment rejected: {why}, and this daemon cannot make images smaller yet"
    ))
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
    fn large_pictures_are_refused() {
        assert_eq!(refusal(&png(2000, 1), 10), None);
        assert!(refusal(&png(1, 2001), 10).unwrap().contains("1x2001"));
        assert!(refusal(&png(1, 1), LARGEST + 1).is_some());
        assert_eq!(refusal(b"<svg/>", 10), None);
    }
}
