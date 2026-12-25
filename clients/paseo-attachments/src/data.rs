//! Pictures that are written out in their address, as in `data:image/png;base64,iVBO…`.

/// What such an address holds, read as a browser does. `None` for any other address, and for one
/// that is broken.
pub fn written_out(address: &str) -> Option<Vec<u8>> {
    let start = address.get(..5)?;
    let rest = start.eq_ignore_ascii_case("data:").then(|| &address[5..])?;
    let (about, body) = rest.split_once(',')?;
    let body = body.split_once('#').map_or(body, |(body, _)| body);
    let bytes = without_escapes(body);
    if is_base64(about) {
        from_base64(&bytes)
    } else {
        Some(bytes)
    }
}

fn is_base64(about: &str) -> bool {
    let last = about.rsplit_once(';').map(|(_, last)| last);
    last.is_some_and(|last| last.trim_matches(' ').eq_ignore_ascii_case("base64"))
}

/// Puts the bytes in place of what is written as `%20`.
fn without_escapes(text: &str) -> Vec<u8> {
    let mut rest = text.as_bytes();
    let mut bytes = Vec::with_capacity(rest.len());
    while let [first, after @ ..] = rest {
        let escaped = match (first, after) {
            (b'%', [high, low, ..]) => hex(*high).zip(hex(*low)),
            _ => None,
        };
        if let Some((high, low)) = escaped {
            bytes.push(high << 4 | low);
            rest = &after[2..];
        } else {
            // An address has no line breaks and tabs.
            if !matches!(first, b'\t' | b'\n' | b'\r') {
                bytes.push(*first);
            }
            rest = after;
        }
    }
    bytes
}

fn hex(digit: u8) -> Option<u8> {
    let value = char::from(digit).to_digit(16)?;
    u8::try_from(value).ok()
}

fn from_base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut text: Vec<u8> = text
        .iter()
        .copied()
        .filter(|byte| !is_space(*byte))
        .collect();
    if text.len().is_multiple_of(4) {
        let ends = text.iter().rev().take(2).take_while(|byte| **byte == b'=');
        text.truncate(text.len() - ends.count());
    }
    if text.len() % 4 == 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    for four in text.chunks(4) {
        let mut bits = 0_u32;
        for byte in four {
            bits = bits << 6 | six_bits(*byte)?;
        }
        bits <<= 6 * (4 - four.len());
        // A character says less than a byte, so there is one byte less than characters.
        bytes.extend_from_slice(&bits.to_be_bytes()[1..four.len()]);
    }
    Some(bytes)
}

const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

fn six_bits(character: u8) -> Option<u32> {
    let value = match character {
        b'A'..=b'Z' => character - b'A',
        b'a'..=b'z' => character - b'a' + 26,
        b'0'..=b'9' => character - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(value.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(address: &str) -> Option<String> {
        written_out(address).map(|bytes| String::from_utf8(bytes).expect("a text"))
    }

    #[test]
    fn what_is_written_out_is_read_as_in_a_browser() {
        // As Chromium's `fetch` answers them.
        for (address, expected) in [
            ("data:image/png;base64,aGVsbG8=", "hello"),
            ("DATA:;BASE64,aGVsbG8", "hello"),
            ("data:text/plain;charset=utf-8; base64 ,aGk", "hi"),
            ("data:;base64,aGVs%0Abg%3D%3D", "heln"),
            ("data:;base64,aGVs bG8=#there", "hello"),
            ("data:,a%20b%2", "a b%2"),
            ("data:;base64,", ""),
            ("data:base64,aGk", "aGk"),
        ] {
            assert_eq!(text(address).as_deref(), Some(expected), "{address}");
        }
    }

    #[test]
    fn what_is_broken_is_nothing() {
        for address in [
            "https://example.com/a.png",
            "data:image/png;base64",
            "data:;base64,aGVsb",
            "data:;base64,aGk=a",
            "data:;base64,a_-k",
            "dät",
            "",
        ] {
            assert_eq!(written_out(address), None, "{address}");
        }
    }
}
