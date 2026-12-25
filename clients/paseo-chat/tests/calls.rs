//! Tells of random tool calls, which has to be what the original app told of them.
//!
//! `clients/compare/record-calls.mjs` made them.

use paseo_chat::{Outcome, Place, Section, Sign, outcome, target, tell};
use paseo_client::chat::{ToolCall, ToolStatus};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    call: Value,
    folder: Option<String>,
    agent: Option<String>,
    told: Value,
}

fn read<T: DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn call(own: &Value) -> ToolCall {
    ToolCall {
        provider: read(&own["provider"]),
        call_id: read(&own["callId"]),
        name: read(&own["name"]),
        mcp: read(&own["mcp"]),
        status: match &*read::<String>(&own["status"]) {
            "running" => ToolStatus::Running,
            "completed" => ToolStatus::Completed,
            "canceled" => ToolStatus::Canceled,
            _ => ToolStatus::Failed(read(&own["error"])),
        },
        detail: read(&own["detail"]),
        metadata: read(&own["metadata"]),
        agent_message: None,
    }
}

fn sign(sign: Sign) -> &'static str {
    match sign {
        Sign::Wrench => "wrench",
        Sign::Terminal => "square_terminal",
        Sign::Eye => "eye",
        Sign::Pencil => "pencil",
        Sign::Magnifier => "search",
        Sign::Robot => "bot",
        Sign::Sparkles => "sparkles",
        Sign::Brain => "brain",
        Sign::Microphone => "mic_vocal",
        Sign::Paseo => "paseo",
    }
}

fn texts(section: Section) -> Vec<String> {
    match section {
        Section::Command { command, output } => {
            let output = output.map(|output| format!("\n\n{output}"));
            vec![format!("$ {command}{}", output.unwrap_or_default())]
        }
        Section::Change(_) => vec!["(a change)".into()],
        Section::File {
            first_line: Some(line),
            path,
            ..
        } if !path.is_empty() => vec![format!("(a file from line {})", line.0)],
        Section::File { text, .. }
        | Section::Code(text)
        | Section::Lines(text)
        | Section::Text(text) => vec![text],
        Section::Value { title, text } | Section::Prose { title, text } => {
            vec![title.into(), text]
        }
        Section::Fields { title, fields } => {
            let fields = fields.into_iter().flat_map(|(name, value)| [name, value]);
            [title.into()].into_iter().chain(fields).collect()
        }
        Section::Blank => vec![],
        Section::Error(text) => vec!["Error".into(), text],
    }
}

fn play_all(stories: &str) {
    let mut count = 0;
    let mut wrong = vec![];
    for story in stories.lines() {
        let story: Story = serde_json::from_str(story).unwrap();
        let call = call(&story.call);
        let place = Place {
            folder: story.folder.as_deref(),
            agent: story.agent.as_deref(),
        };
        let told = tell(&call, place);
        let mut own = json!({
            "label": told.label, "about": told.about, "sign": sign(told.sign),
            "isWaiting": told.is_waiting, "opens": told.opens, "file": told.file,
            "target": target(&call),
            "outcome": outcome(&call).map(|outcome| match outcome {
                Outcome::Pending => "pending",
                Outcome::Approved => "approved",
                Outcome::Rejected => "rejected",
                Outcome::Canceled => "canceled",
            }),
        });
        let mut shown: Vec<_> = told.sections.iter().cloned().flat_map(texts).collect();
        if told.sections.is_empty() && !told.is_waiting {
            shown.push("No additional details available".into());
        }
        own["texts"] = json!(shown);
        own.as_object_mut()
            .unwrap()
            .retain(|_, value| !value.is_null());
        if own != story.told {
            wrong.push(format!(
                "{}\nhere:     {own}\noriginal: {}",
                story.call, story.told
            ));
        }
        count += 1;
    }
    assert!(count > 0);
    assert!(
        wrong.is_empty(),
        "{} of {count} calls are wrong:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(5)].join("\n\n")
    );
}

#[test]
fn calls_say_what_they_say_in_the_original() {
    play_all(include_str!("original-calls.jsonl"));
}

#[test]
#[ignore = "needs new calls in PASEO_CALLS"]
fn a_new_call_does_too() {
    let file = std::env::var("PASEO_CALLS").expect("PASEO_CALLS names a file");
    play_all(&std::fs::read_to_string(file).unwrap());
}
