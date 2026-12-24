//! Keeps every item small enough to send. A tool can return many megabytes, such as a picture.
//!
//! The rules and numbers are Paseo's, so that both leave the same text. They count UTF-16 units and
//! a fixed cost for each value, not the exact size of the JSON.

use serde_json::Value;

use super::Item;

const TOOL_CALL: usize = 64 * 1024;
const OTHER: usize = 256 * 1024;
const VALUE_COST: usize = 8;
const NOTE_COST: usize = 32;
/// Shorter texts stay whole, since they can be names, paths and ids.
const SHORT: usize = 1024;
const DEEPEST: usize = 64;

impl Item {
    /// The item, with its longest texts cut if it is too large.
    #[must_use]
    pub fn limited(self) -> Self {
        let largest = match &self {
            // Most items are short messages, which are not worth a closer look.
            Self::AssistantMessage { text, .. } | Self::Reasoning { text }
                if text.len() < OTHER / 2 =>
            {
                return self;
            }
            Self::ToolCall(_) => TOOL_CALL,
            _ => OTHER,
        };
        let Ok(value) = serde_json::to_value(&self) else {
            return self;
        };
        let mut size = Size::default();
        size.measure(&value, 0);
        if !size.too_deep && size.values + size.texts.iter().sum::<usize>() <= largest {
            return self;
        }
        // Texts get what the values leave, but at least half, less some room for escaping.
        let long = size.texts.iter().filter(|&&length| length > SHORT).count();
        let room = (largest * 15 / 16)
            .saturating_sub(size.values.min(largest / 2))
            .saturating_sub(NOTE_COST * long);
        let mut cut = Cut {
            longest: longest_text(&size.texts, room).max(SHORT),
            left: i64::try_from(largest).unwrap_or(i64::MAX),
        };
        serde_json::from_value(cut.value(value, 0)).unwrap_or(self)
    }
}

#[derive(Default)]
struct Size {
    values: usize,
    texts: Vec<usize>,
    too_deep: bool,
}

impl Size {
    fn measure(&mut self, value: &Value, depth: usize) {
        self.values += VALUE_COST;
        if depth > DEEPEST {
            self.too_deep = true;
            return;
        }
        match value {
            Value::String(text) => self.texts.push(units(text)),
            Value::Array(all) => all.iter().for_each(|one| self.measure(one, depth + 1)),
            Value::Object(fields) => {
                for (name, one) in fields {
                    self.values += units(name);
                    self.measure(one, depth + 1);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The largest length for which all texts fit in `room`, once they are cut to it.
fn longest_text(lengths: &[usize], room: usize) -> usize {
    let (mut low, mut high) = (0, lengths.iter().copied().max().unwrap_or(0));
    while low < high {
        let middle = (low + high).div_ceil(2);
        let total: usize = lengths.iter().map(|&length| length.min(middle)).sum();
        if total <= room {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

struct Cut {
    longest: usize,
    left: i64,
}

impl Cut {
    fn spend(&mut self, cost: usize) {
        self.left -= i64::try_from(cost).unwrap_or(i64::MAX);
    }

    fn value(&mut self, value: Value, depth: usize) -> Value {
        self.spend(VALUE_COST);
        if depth > DEEPEST {
            return "…[truncated]".into();
        }
        match value {
            Value::String(text) => {
                let text = self.text(text);
                self.spend(units(&text));
                text.into()
            }
            Value::Array(all) => {
                let mut kept = vec![];
                for one in all {
                    let before = self.left;
                    let one = self.value(one, depth + 1);
                    if self.left < 0 {
                        // The rest goes too. A note in its place could be of the wrong type.
                        self.left = before;
                        break;
                    }
                    kept.push(one);
                }
                kept.into()
            }
            Value::Object(fields) => {
                let cut = fields.into_iter().map(|(name, one)| {
                    self.spend(units(&name));
                    let one = self.value(one, depth + 1);
                    (name, one)
                });
                Value::Object(cut.collect())
            }
            other => other,
        }
    }

    fn text(&self, text: String) -> String {
        let length = units(&text);
        if length <= self.longest {
            return text;
        }
        // A part of a picture is of no use.
        if text.starts_with("data:") {
            return note(length);
        }
        let mut kept = 0;
        let start = text.chars().take_while(|letter| {
            kept += letter.len_utf16();
            kept <= self.longest
        });
        start.collect::<String>() + &note(length - self.longest)
    }
}

/// Says how much is missing.
fn note(units: usize) -> String {
    let tenths = |size: usize| {
        let tenths = (units * 20 + size) / (2 * size);
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    let size = match units {
        0..1024 => format!("{units} B"),
        1024..1_048_576 => format!("{} KB", tenths(1024)),
        _ => format!("{} MB", tenths(1024 * 1024)),
    };
    format!("…[truncated {size}]")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn call(detail: &Value) -> Item {
        serde_json::from_value(json!({
            "type": "tool_call", "callId": "c", "name": "look", "status": "completed",
            "error": null, "detail": detail,
        }))
        .unwrap()
    }

    fn detail(item: Item) -> Value {
        let Item::ToolCall(call) = item.limited() else {
            panic!("it is another kind now");
        };
        call.detail
    }

    #[test]
    fn what_fits_stays_the_same() {
        let small = json!({ "type": "unknown", "input": "a".repeat(60_000), "output": [1, null] });
        assert_eq!(detail(call(&small)), small);
    }

    #[test]
    fn a_picture_goes_and_a_long_text_is_cut() {
        let picture = format!("data:{}", "A".repeat(3 * 1024 * 1024 - 5));
        let cut = detail(call(
            &json!({ "type": "unknown", "input": "é".repeat(90_000), "output": picture }),
        ));
        assert_eq!(cut["output"], "…[truncated 3.0 MB]");
        let text = cut["input"].as_str().unwrap();
        assert!(text.starts_with("éé") && text.contains("…[truncated "));
        // The lengths are what Paseo leaves of the same item.
        assert_eq!(units(text), 30_630);
    }

    #[test]
    fn a_long_list_loses_its_end() {
        let rows = vec!["row"; 20_000];
        let cut = detail(call(&json!({ "type": "unknown", "output": rows })));
        let kept = cut["output"].as_array().unwrap();
        assert_eq!(kept.len(), 5_944);
        assert!(kept.iter().all(|row| row == "row"));
    }

    #[test]
    fn a_long_message_is_cut_later_than_a_tool_call() {
        let message = |length| Item::Reasoning {
            text: "a".repeat(length),
        };
        assert_eq!(message(200_000).limited(), message(200_000));
        assert_ne!(message(300_000).limited(), message(300_000));
    }
}
