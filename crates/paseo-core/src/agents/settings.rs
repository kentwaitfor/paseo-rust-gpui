//! What a provider lets the user set besides the model and the mode.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// In the form that Paseo saves and sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Setting {
    Select {
        /// Its name among the provider's options.
        key: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        /// "icon" if the desktop app shows no text on the button.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desktop_trigger: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default_value: Option<String>,
        choices: Vec<Choice>,
    },
    Toggle {
        key: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

impl Setting {
    pub fn key(&self) -> &str {
        match self {
            Self::Select { key, .. } | Self::Toggle { key, .. } => key,
        }
    }

    /// What applies when the user chose `chosen`, or nothing.
    pub fn value(&self, chosen: Option<&Value>) -> Value {
        match self {
            Self::Select { default_value, .. } => chosen
                .filter(|chosen| chosen.is_string())
                .cloned()
                .unwrap_or_else(|| default_value.clone().into()),
            Self::Toggle { .. } => (chosen == Some(&Value::Bool(true))).into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_setting_has_paseos_form_and_falls_back_to_its_default() {
        let form = json!({
            "type": "select", "key": "speed", "label": "Speed", "desktopTrigger": "icon",
            "defaultValue": "default", "choices": [{ "value": "default", "label": "Normal" }],
        });
        let speed: Setting = serde_json::from_value(form.clone()).unwrap();
        assert_eq!(serde_json::to_value(&speed).unwrap(), form);
        assert_eq!(speed.value(None), "default");
        assert_eq!(speed.value(Some(&json!("fast"))), "fast");
        let plan: Setting =
            serde_json::from_value(json!({ "type": "toggle", "key": "p", "label": "Plan" }))
                .unwrap();
        assert_eq!(plan.value(None), false);
        assert_eq!(plan.value(Some(&json!(true))), true);
    }
}
