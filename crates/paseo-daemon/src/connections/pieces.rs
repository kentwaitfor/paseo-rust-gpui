//! A long text in pieces of one size. One large buffer would be copied each time it grows, and
//! some systems keep such buffers after they are freed.

use std::io::{self, Cursor, Read};

const PIECE: usize = 512 * 1024;

#[derive(Default)]
pub struct Pieces {
    /// None of them is empty. A character can go on in the next one.
    pieces: Vec<Vec<u8>>,
    len: usize,
}

impl Pieces {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn push(&mut self, text: &str) {
        let mut rest = text.as_bytes();
        self.len += rest.len();
        while !rest.is_empty() {
            match self.pieces.last_mut() {
                Some(last) if last.len() < PIECE => {
                    let (now, later) = rest.split_at(rest.len().min(PIECE - last.len()));
                    last.extend_from_slice(now);
                    rest = later;
                }
                _ => self.pieces.push(Vec::with_capacity(PIECE)),
            }
        }
    }

    /// Adds another text without copying it.
    pub fn append(&mut self, mut other: Self) {
        self.pieces.append(&mut other.pieces);
        self.len += other.len;
    }

    /// Its length as JavaScript counts it.
    pub fn letters(&self) -> usize {
        // Each character has one byte that begins it. Those of four bytes count twice.
        let count = |byte: &u8| usize::from(byte & 0xC0 != 0x80) + usize::from(*byte >= 0xF0);
        self.pieces.iter().flatten().map(count).sum()
    }

    pub fn whole(&self) -> Vec<u8> {
        self.pieces.concat()
    }

    pub fn reader(&self) -> impl Read + '_ {
        Reader::new(self.pieces.iter())
    }

    /// Frees each piece once it is read.
    pub fn into_reader(self) -> impl Read {
        Reader::new(self.pieces.into_iter())
    }
}

struct Reader<I: Iterator> {
    pieces: I,
    now: Option<Cursor<I::Item>>,
}

impl<I: Iterator> Reader<I> {
    fn new(mut pieces: I) -> Self {
        let now = pieces.next().map(Cursor::new);
        Self { pieces, now }
    }
}

impl<I: Iterator<Item: AsRef<[u8]>>> Read for Reader<I> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while let Some(now) = &mut self.now {
            let count = now.read(into)?;
            if count > 0 || into.is_empty() {
                return Ok(count);
            }
            self.now = self.pieces.next().map(Cursor::new);
        }
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_in_pieces_is_the_same_text() {
        let text = "aé\u{20ac}\u{1f600}".repeat(PIECE / 5);
        let mut pieces = Pieces::default();
        pieces.push("(");
        let mut more = Pieces::default();
        for part in [&text[..10], "", &text[10..]] {
            more.push(part);
        }
        pieces.append(more);
        pieces.push(")");
        let whole = format!("({text})");
        assert!(pieces.pieces.iter().all(|piece| piece.capacity() == PIECE));
        assert_eq!(pieces.len(), whole.len());
        assert_eq!(pieces.letters(), whole.encode_utf16().count());
        assert!(pieces.whole() == whole.as_bytes());
        let mut read = [String::new(), String::new()];
        pieces.reader().read_to_string(&mut read[0]).unwrap();
        pieces.into_reader().read_to_string(&mut read[1]).unwrap();
        assert!(read == [&*whole, &*whole]);
    }
}
