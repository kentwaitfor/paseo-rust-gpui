//! The entries of a page as the text that is sent. A page can be very large, so its entries are
//! written one by one and never are in memory all at once.

use std::ops::ControlFlow;

use paseo_core::timeline::Entry;
use paseo_protocol::encode;

use super::outbox::TooLarge;
use super::pieces::Pieces;
use super::provider_requests::Rows;
use super::{describe_agent, wire};

/// The longest text that Node can make, in JavaScript's letters. Paseo gives no answer at all if a
/// page is longer.
pub const LONGEST_TEXT: usize = 536_870_888;

/// How a message writes that it has no entries.
const NONE: &str = "\"entries\":[]";

/// Entries with commas between them.
#[derive(Default)]
pub struct Written {
    /// What the client knows.
    rows: Rows,
    /// Empty once the entries are too large to be sent.
    text: Pieces,
    /// How long they are, as JavaScript counts. Only counted once they are too large.
    letters: Option<usize>,
}

impl Written {
    pub fn new(rows: Rows) -> Self {
        Self {
            rows,
            ..Self::default()
        }
    }

    /// Adds an entry, unless the client does not know its kind. Breaks off when more entries make
    /// no difference. This only fails if the core and the protocol disagree.
    pub fn add(&mut self, entry: &Entry) -> serde_json::Result<ControlFlow<()>> {
        let entry = describe_agent::entry(entry)?;
        if !self.rows.know(&entry.item) {
            return Ok(ControlFlow::Continue(()));
        }
        let entry = encode(&entry)?;
        if let Some(letters) = &mut self.letters {
            *letters += 1 + entry.encode_utf16().count();
            if *letters > LONGEST_TEXT {
                return Ok(ControlFlow::Break(()));
            }
            return Ok(ControlFlow::Continue(()));
        }
        if !self.text.is_empty() {
            self.text.push(",");
        }
        self.text.push(&entry);
        if self.text.len() > wire::LARGEST {
            self.letters = Some(self.text.letters());
            self.text = Pieces::default();
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Puts the entries into a message that has none.
    pub fn within(self, message: &str) -> Result<Pieces, TooLarge> {
        if let Some(letters) = self.letters {
            let letters = letters + message.encode_utf16().count();
            return Err(TooLarge { letters });
        }
        // It is the last one, because only numbers and an error follow, and quotes in an error are
        // escaped.
        let place = message.rfind(NONE).map(|start| start + NONE.len() - 1);
        let (before, after) = message.split_at(place.unwrap_or(message.len()));
        let mut page = Pieces::default();
        page.push(before);
        if !after.is_empty() {
            page.append(self.text);
            page.push(after);
        }
        if page.len() > wire::LARGEST {
            let letters = page.letters();
            return Err(TooLarge { letters });
        }
        Ok(page)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn row(item: Value) -> Entry {
        serde_json::from_value(json!({
            "provider": "mock", "item": item, "timestamp": "t", "seqStart": 1, "seqEnd": 1,
            "sourceSeqRanges": [{ "startSeq": 1, "endSeq": 1 }], "collapsed": [],
        }))
        .unwrap()
    }

    fn reply(text: &str) -> Entry {
        row(json!({ "type": "assistant_message", "text": text }))
    }

    fn message(entries: &[&Entry]) -> String {
        let entries: Vec<_> = entries
            .iter()
            .map(|entry| describe_agent::entry(entry).unwrap())
            .collect();
        encode(&json!({
            "agent": { "entries": [] }, "entries": entries, "error": "no \"entries\":[] here",
        }))
        .unwrap()
    }

    #[test]
    fn a_page_is_the_same_as_one_that_was_written_at_once() {
        let half = paseo_protocol::text::from_wire(r#""a \ud83d""#).into_owned();
        let half: String = serde_json::from_str(&half).unwrap();
        let replies = [reply("\"entries\":[]"), reply(&half), reply("\u{1f600}")];
        let notice = row(json!({ "type": "notification", "level": "warning", "message": "m" }));
        let write = |rows, entries: &[&Entry]| {
            let mut written = Written::new(rows);
            for entry in entries {
                assert!(written.add(entry).unwrap().is_continue());
            }
            String::from_utf8(written.within(&message(&[])).unwrap().whole()).unwrap()
        };
        let [one, two, three] = &replies;
        let old = Rows::default();
        assert_eq!(write(old, &[]), message(&[]));
        assert_eq!(write(old, &[one, two, three]), message(&[one, two, three]));

        assert_eq!(write(old, &[&notice, one]), message(&[one]));
        assert_eq!(write(old, &[&notice]), message(&[]));
        let new = Rows {
            notifications: true,
            ..old
        };
        assert_eq!(write(new, &[&notice, one]), message(&[&notice, one]));
    }

    #[test]
    fn a_page_that_is_too_large_is_counted_and_not_kept() {
        let large = reply(&"\u{e9}".repeat(wire::LARGEST / 4));
        let mut written = Written::default();
        for _ in 0..3 {
            assert!(written.add(&large).unwrap().is_continue());
        }
        assert!(written.text.is_empty());
        let whole = message(&[&large, &large, &large]);
        let error = written.within(&message(&[])).map(|_| ()).unwrap_err();
        assert_eq!(error.letters, whole.encode_utf16().count());

        let mut written = Written {
            letters: Some(LONGEST_TEXT - 1),
            ..Written::default()
        };
        assert!(written.add(&reply("a")).unwrap().is_break());
        let error = written.within("").map(|_| ()).unwrap_err();
        assert!(error.letters > LONGEST_TEXT);
    }
}
