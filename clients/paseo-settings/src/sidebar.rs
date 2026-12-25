//! What a person put into the sidebar.

use serde_json::{Value, json};

const USAGE: &str = "usage";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    key: String,
    is_shown: bool,
}

/// The rows above the icons at the end of the sidebar, in their order. A key that this crate does
/// not know is of a plugin, and stays where it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SidebarFooter(Vec<Row>);

impl SidebarFooter {
    /// One row that is no good spoils them all.
    pub(crate) fn read(value: &Value) -> Self {
        let row = |row: &Value| {
            Some(Row {
                key: row.get("key")?.as_str()?.to_owned(),
                is_shown: row.get("visible")?.as_bool()?,
            })
        };
        let rows = value.as_array().and_then(|rows| {
            let rows = rows.iter().map(row);
            rows.collect::<Option<_>>()
        });
        Self(rows.unwrap_or_default())
    }

    pub(crate) fn to_value(&self) -> Value {
        let row = |row: &Row| json!({ "key": row.key, "visible": row.is_shown });
        self.0.iter().map(row).collect()
    }

    pub fn shows_usage(&self) -> bool {
        let row = self.0.iter().find(|row| row.key == USAGE);
        row.is_none_or(|row| row.is_shown)
    }

    pub fn show_usage(&mut self, is_shown: bool) {
        // Only the first row with a key counts.
        let mut rows: Vec<Row> = vec![];
        for row in self.0.drain(..) {
            if !rows.iter().any(|known| known.key == row.key) {
                rows.push(row);
            }
        }
        if let Some(row) = rows.iter_mut().find(|row| row.key == USAGE) {
            row.is_shown = is_shown;
        } else {
            let key = USAGE.into();
            rows.push(Row { key, is_shown });
        }
        self.0 = rows;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_is_there_until_somebody_hides_it() {
        let mut footer = SidebarFooter::default();
        assert!(footer.shows_usage());
        footer.show_usage(false);
        assert!(!footer.shows_usage());
        let kept = json!([{ "key": "usage", "visible": false }]);
        assert_eq!(footer.to_value(), kept);
        assert_eq!(SidebarFooter::read(&kept), footer);
    }

    #[test]
    fn rows_of_plugins_stay_where_they_are() {
        let row = |key, visible| json!({ "key": key, "visible": visible });
        let kept = json!([
            row("plugin:a:b", false),
            row("usage", true),
            row("usage", false),
            row("plugin:c:d", true),
            row("plugin:a:b", true),
        ]);
        let mut footer = SidebarFooter::read(&kept);
        assert!(footer.shows_usage());
        footer.show_usage(false);
        let after = json!([
            row("plugin:a:b", false),
            row("usage", false),
            row("plugin:c:d", true),
        ]);
        assert_eq!(footer.to_value(), after);
    }

    #[test]
    fn a_damaged_row_spoils_them_all() {
        let kept = json!([{ "key": "usage", "visible": false }, { "key": "usage" }]);
        assert!(SidebarFooter::read(&kept).shows_usage());
    }
}
