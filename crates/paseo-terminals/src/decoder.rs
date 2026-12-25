//! Turns output that is cut anywhere into text.

/// Clients get text, so bytes that are no UTF-8 become U+FFFD, for them and for the screen alike.
#[derive(Debug, Default)]
pub struct Decoder {
    /// The start of a character whose rest has not come yet.
    cut: Vec<u8>,
}

impl Decoder {
    pub fn take(&mut self, output: &[u8]) -> String {
        let mut bytes = std::mem::take(&mut self.cut);
        bytes.extend_from_slice(output);
        let mut text = String::with_capacity(bytes.len());
        let mut chunks = bytes.utf8_chunks().peekable();
        while let Some(chunk) = chunks.next() {
            text.push_str(chunk.valid());
            let invalid = chunk.invalid();
            if chunks.peek().is_none() && is_cut(invalid) {
                self.cut = invalid.to_vec();
            } else if !invalid.is_empty() {
                text.push(char::REPLACEMENT_CHARACTER);
            }
        }
        text
    }
}

/// Whether more bytes could still make a character of this.
fn is_cut(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_err_and(|error| error.error_len().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_does_not_matter_where_the_output_is_cut() {
        let output = b"a\xc3\xa9\xf0\x9f\x99\x82\xff\xe2\x82b\xe2\x82\xac\xf0\x9f";
        for length in 1..=output.len() {
            let mut decoder = Decoder::default();
            let text: String = output
                .chunks(length)
                .map(|part| decoder.take(part))
                .collect();
            assert_eq!(text, "aé🙂\u{fffd}\u{fffd}b€", "{length}");
            assert_eq!(decoder.take(b"\x99\x82!"), "🙂!");
        }
    }
}
