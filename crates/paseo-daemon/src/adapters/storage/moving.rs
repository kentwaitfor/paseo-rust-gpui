//! An agent's move to another provider while it goes on, in the form that Paseo saves.

use paseo_core::agents::{Config, Former};
use paseo_core::timeline::Summary;
use serde_json::{Value, json};

use super::records::{config, config_fields, former, persistence};

#[derive(Debug, Clone, PartialEq)]
pub struct Moving {
    pub id: String,
    /// The user's message that the new provider gets first.
    pub message: String,
    pub from_provider: String,
    pub from: Option<Former>,
    pub from_model: Option<String>,
    pub to_provider: String,
    pub config: Config,
    pub to: Option<Former>,
    pub context: Summary,
    /// The number of the row that tells of the move. The move counts from then on.
    pub marker: Option<u64>,
}

impl Moving {
    pub(super) fn read(text: &str) -> serde_json::Result<Self> {
        let saved: Value = serde_json::from_str(text)?;
        let text = |name: &str| saved[name].as_str().map(str::to_owned);
        let done = saved["phase"] == "marker_committed";
        Ok(Self {
            id: text("id").unwrap_or_default(),
            message: text("messageId").unwrap_or_default(),
            from_provider: text("fromProvider").unwrap_or_default(),
            from: former(&saved["fromPersistence"]),
            from_model: text("fromModel"),
            to_provider: text("toProvider").unwrap_or_default(),
            config: config(&saved["toConfig"])?,
            to: former(&saved["targetPersistence"]),
            context: serde_json::from_value(saved["context"].clone())?,
            marker: done.then(|| saved["markerSeq"].as_u64().unwrap_or_default()),
        })
    }

    pub(super) fn write(&self) -> String {
        let mut saved = json!({
            "id": self.id,
            "messageId": self.message,
            "fromProvider": self.from_provider,
            "fromPersistence": self.from.as_ref().map(persistence),
            "fromModel": self.from_model,
            "toProvider": self.to_provider,
            "toConfig": config_fields(&self.config),
            "targetPersistence": self.to.as_ref().map(persistence),
            "context": self.context,
            "phase": if self.marker.is_some() { "marker_committed" } else { "preparing" },
        });
        if let Some(marker) = self.marker {
            saved["markerSeq"] = marker.into();
        }
        saved.to_string()
    }
}

#[cfg(test)]
mod tests {
    use paseo_core::agents::Saved;

    use super::*;

    #[test]
    fn a_move_reads_back_as_it_was() {
        let one = |provider: &str| Former {
            provider: provider.into(),
            saved: Saved {
                id: "s".into(),
                native_handle: Some("n".into()),
                ..Saved::default()
            },
        };
        let mut moving = Moving {
            id: "i".into(),
            message: "m".into(),
            from_provider: "p".into(),
            from: Some(one("p")),
            from_model: None,
            to_provider: "q".into(),
            config: Config {
                mode: Some("plan".into()),
                ..Config::default()
            },
            to: None,
            context: Summary::default(),
            marker: None,
        };
        assert_eq!(Moving::read(&moving.write()).unwrap(), moving);
        moving.marker = Some(7);
        moving.to = Some(one("q"));
        assert_eq!(Moving::read(&moving.write()).unwrap(), moving);
        assert!(moving.write().contains("\"phase\":\"marker_committed\""));
    }
}
