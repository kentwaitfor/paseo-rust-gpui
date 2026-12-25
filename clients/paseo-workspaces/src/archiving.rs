//! What would be lost with a workspace.

use paseo_protocol::{WorkspaceArchiveWarning, WorkspaceArchiveWarningParamsValue as Value};

/// The title and the text of the question before a workspace is archived. `None` if nothing would
/// be lost.
pub fn question_before_archiving(
    name: &str,
    warnings: &[WorkspaceArchiveWarning],
) -> Option<(String, String)> {
    let losses: Vec<_> = warnings.iter().map(describe_loss).collect();
    (!losses.is_empty()).then(|| (format!("Archive \"{name}\"?"), losses.join("\n")))
}

/// In the app's own words if it knows the warning, and otherwise in those of the daemon.
pub fn describe_loss(warning: &WorkspaceArchiveWarning) -> String {
    if let Some(plugin) = &warning.plugin {
        return format!("{}: {}", plugin.name, warning.message);
    }
    known(warning).unwrap_or_else(|| warning.message.clone())
}

fn known(warning: &WorkspaceArchiveWarning) -> Option<String> {
    let number = |name: &str| match warning.params.as_ref()?.get(name)? {
        Value::Number(number) => Some(number.0),
        Value::Text(_) | Value::Bool(_) => None,
    };
    Some(match warning.code.as_deref()? {
        "agents.running" => {
            let agents = several(number("count")?, "running agent");
            format!("{agents} will be stopped (Undo cannot resume a stopped turn)")
        }
        "worktree.uncommitted_changes" => {
            let files = several(number("files")?, "uncommitted file");
            let lines = [("additions", "added line"), ("deletions", "deleted line")];
            let lines = lines.into_iter().filter_map(|(name, what)| {
                let many = number(name).filter(|many| *many > 0.)?;
                Some(several(many, what))
            });
            let lines: Vec<_> = lines.collect();
            let lines = match lines.is_empty() {
                true => String::new(),
                false => format!(" ({})", lines.join(", ")),
            };
            format!("{files} will be permanently deleted{lines}")
        }
        "directory.not_empty" => {
            let many = number("entries")?;
            let items = several(many, "item");
            format!("{items} in the folder will be permanently deleted")
        }
        "check_failed" => format!("Couldn't check this workspace: {}", warning.message),
        _ => return None,
    })
}

#[expect(clippy::float_cmp, reason = "whole numbers")]
fn several(many: f64, what: &str) -> String {
    format!("{many} {what}{}", if many == 1. { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn describe(warning: Value) -> String {
        describe_loss(&serde_json::from_value(warning).unwrap())
    }

    #[test]
    fn known_warnings_have_the_words_of_the_app() {
        let told = |code: &str, params: Value| {
            describe(json!({ "message": "said", "code": code, "params": params }))
        };
        assert_eq!(
            told("agents.running", json!({ "count": 1 })),
            "1 running agent will be stopped (Undo cannot resume a stopped turn)"
        );
        let changes = "worktree.uncommitted_changes";
        assert_eq!(
            told(
                changes,
                json!({ "files": 2, "additions": 1, "deletions": 3 })
            ),
            "2 uncommitted files will be permanently deleted (1 added line, 3 deleted lines)"
        );
        assert_eq!(
            told(changes, json!({ "files": 1, "additions": 0 })),
            "1 uncommitted file will be permanently deleted"
        );
        assert_eq!(
            told("directory.not_empty", json!({ "entries": 5 })),
            "5 items in the folder will be permanently deleted"
        );
        assert_eq!(
            told("check_failed", json!({})),
            "Couldn't check this workspace: said"
        );
        assert_eq!(told("agents.running", json!({ "count": "many" })), "said");
        assert_eq!(told("something.new", json!({})), "said");
    }

    #[test]
    fn a_plugin_is_named() {
        let warning = json!({
            "message": "said", "code": "check_failed", "plugin": { "id": "p", "name": "Notes" },
        });
        assert_eq!(describe(warning), "Notes: said");
    }

    #[test]
    fn without_a_loss_there_is_no_question() {
        assert_eq!(question_before_archiving("one", &[]), None);
        let warnings = json!([{ "message": "a" }, { "message": "b" }]);
        let warnings: Vec<_> = serde_json::from_value(warnings).unwrap();
        let asked = question_before_archiving("one", &warnings);
        assert_eq!(asked, Some(("Archive \"one\"?".into(), "a\nb".into())));
    }
}
