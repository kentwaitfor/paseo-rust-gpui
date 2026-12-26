//! What Paseo's checker says about the arguments of the tools for schedules, besides their schemas.

use paseo_core::schedules::words::duration;
use paseo_core::schedules::{Cadence, ScheduleError};
use serde_json::{Map, Value};

use crate::schedules::clock::{Clocks, now};

/// Texts without the spaces around them, by tool.
const TRIMMED: [(&str, &[&str]); 3] = [
    ("create_schedule", &["prompt", "cron", "timezone"]),
    ("create_heartbeat", &["prompt", "cron", "timezone"]),
    (
        "update_schedule",
        &["timezone", "prompt", "provider", "model", "mode", "cwd"],
    ),
];

/// What is wrong with a text. The schema still finds the rest.
pub fn mistake(tool: &str, field: &str, text: &mut String) -> Option<String> {
    let (_, trimmed) = TRIMMED.iter().find(|(name, _)| *name == tool)?;
    if field == "expiresIn" {
        return duration(text).err().map(|error| error.to_string());
    }
    if trimmed.contains(&field) {
        *text = text.trim().to_owned();
    }
    let required = tool != "update_schedule" && ["prompt", "cron"].contains(&field);
    (required && text.is_empty()).then(|| format!("{field} is required"))
}

/// What is wrong with the time that a schedule would run at.
pub fn wrong_time(tool: &str, given: &Map<String, Value>) -> Option<String> {
    TRIMMED.iter().find(|(name, _)| *name == tool)?;
    let text = |name: &str| given.get(name).and_then(Value::as_str).map(str::trim);
    let cadence = Cadence::Cron {
        expression: text("cron").filter(|cron| !cron.is_empty())?.into(),
        zone: text("timezone").map(str::to_owned),
    };
    let next = cadence.check(&Clocks);
    let error = next.and_then(|()| cadence.next(now(), &Clocks)).err()?;
    let field = match error {
        ScheduleError::Zone(_) => "timezone",
        _ => "cron",
    };
    Some(format!("{field}: {error}"))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::{TOOLS, arguments};

    #[test]
    fn times_are_checked_before_a_tool_is_used() {
        let check = |tool: &str, mut given: serde_json::Value| {
            let schema = TOOLS.iter().find(|one| one.name == tool).unwrap();
            let given = given.as_object_mut().unwrap();
            arguments::check(tool, &schema.input, given).map(|()| given.clone())
        };
        let fine = json!({ "prompt": " Look ", "cron": " 0 9 * * * ", "timezone": " UTC " });
        let trimmed = json!({ "prompt": "Look", "cron": "0 9 * * *", "timezone": "UTC" });
        let found = check("create_heartbeat", fine).unwrap();
        assert_eq!(found, *trimmed.as_object().unwrap());
        let fields = "cron: Cron expressions must have 5 fields";
        for (given, said) in [
            (json!({ "cron": "x" }), fields.to_owned()),
            (
                json!({ "prompt": " ", "cron": "x" }),
                format!("prompt: prompt is required, {fields}"),
            ),
            (
                json!({ "timezone": "No/Where" }),
                "timezone: Invalid cron time zone: No/Where".into(),
            ),
            (
                json!({ "timezone": " " }),
                "timezone: Too small: expected string to have >=1 characters, \
                 timezone: Invalid cron time zone: "
                    .into(),
            ),
            // A value of the wrong kind hides what comes after it.
            (
                json!({ "cron": "x", "name": 3 }),
                "name: Invalid input: expected string, received number".into(),
            ),
            (
                json!({ "expiresIn": "soon" }),
                "expiresIn: Invalid duration format: soon. Use formats like: 5m, 30s, 1h, 2h30m"
                    .into(),
            ),
        ] {
            let mut all = json!({ "prompt": "Look", "cron": "0 9 * * *" });
            let more = given.as_object().unwrap().clone();
            all.as_object_mut().unwrap().extend(more);
            assert_eq!(check("create_heartbeat", all), Err(said), "{given}");
        }
        assert!(check("update_schedule", json!({ "id": "a", "cron": " " })).is_ok());
    }
}
