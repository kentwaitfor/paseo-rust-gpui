//! The tools that Paseo gives to agents.

use std::borrow::Cow;

use paseo_client::chat::ToolCall;
use paseo_protocol::AgentPermissionRequestPayloadMcp as Mcp;
use serde_json::Value;

use crate::json::number;
use crate::work::capitalized;

mod catalog;
mod details;

use catalog::{About, TOOLS, Tool};
pub(crate) use details::sections;

/// What a call did, such as "Created agent", if it was one of Paseo's tools.
pub(crate) fn action(name: &str, mcp: Option<&Mcp>) -> Option<Cow<'static, str>> {
    let name = own_name(name, mcp).filter(|name| !name.is_empty())?;
    Some(known(&name).map_or_else(
        || Cow::Owned(readable(&name)),
        |tool| Cow::Borrowed(tool.done),
    ))
}

fn known(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The label of a call and what stands after it, if it was one of Paseo's tools. `agent` is the
/// title of the agent that it is about, if that is known.
pub(crate) fn label(
    call: &ToolCall,
    input: &Value,
    agent: Option<&str>,
) -> Option<(Cow<'static, str>, Option<String>)> {
    let name = own_name(&call.name, call.mcp.as_ref()).filter(|name| !name.is_empty())?;
    let Some(tool) = known(&name) else {
        return Some((Cow::Owned(readable(&name)), None));
    };
    let agent = agent
        .map(String::from)
        .or_else(|| target(input).map(String::from));
    Some((Cow::Borrowed(tool.label), about(&tool.about, input, agent)))
}

/// The ID of the agent that a call is about.
pub(crate) fn target(input: &Value) -> Option<&str> {
    input["agentId"].as_str().filter(|id| !id.is_empty())
}

fn about(about: &About, input: &Value, agent: Option<String>) -> Option<String> {
    let first = |fields: &[&str]| {
        fields
            .iter()
            .map(|field| &input[field])
            .find(|value| is_there(value))
    };
    let agent = || agent.as_deref().and_then(short);
    match about {
        About::Nothing => None,
        About::First(fields) => first(fields).and_then(told),
        About::Agent => agent(),
        About::FieldOrAgent(field) => first(&[field]).map_or_else(agent, told),
        About::Workspace => match first(&["title", "branchName", "branch"]) {
            Some(name) => told(name),
            None => {
                let mut parts = input["path"].as_str()?.rsplit(['/', '\\']);
                parts.find(|part| !part.is_empty()).and_then(short)
            }
        },
        About::Size => {
            let size = |side: &str| input[side].is_number().then(|| number(&input[side]));
            Some(format!("{}×{}", size("width")?, size("height")?))
        }
    }
}

fn is_there(value: &Value) -> bool {
    match value {
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(list) => !list.is_empty(),
        other => other.is_number(),
    }
}

fn told(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => short(text),
        Value::Number(_) => Some(number(value)),
        Value::Array(list) => {
            let first = short(list.first()?.as_str()?)?;
            Some(match list.len() - 1 {
                0 => first,
                more => format!("{first} +{more}"),
            })
        }
        _ => None,
    }
}

/// One line of a text that can be very long. Lengths are counted as in JavaScript.
fn short(text: &str) -> Option<String> {
    const LONGEST: usize = 120;
    let start = start_of(text, LONGEST * 4);
    let line = start.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return None;
    }
    if start.len() == text.len() && line.encode_utf16().count() <= LONGEST {
        return Some(line);
    }
    Some(format!("{}…", start_of(&line, LONGEST - 1).trim_end()))
}

/// So many UTF-16 units of a text, without cutting a character.
fn start_of(text: &str, units: usize) -> &str {
    let mut left = units;
    let end = text.char_indices().find(|(_, char)| {
        let fits = char.len_utf16() <= left;
        left = left.saturating_sub(char.len_utf16());
        !fits
    });
    end.map_or(text, |(end, _)| &text[..end])
}

/// The name of one of Paseo's tools, without that of the server.
fn own_name(name: &str, mcp: Option<&Mcp>) -> Option<String> {
    if has_sign(name, mcp) {
        return leaf(name, mcp);
    }
    if mcp.is_some() {
        return None;
    }
    let name = normalized(name);
    let tool = name.strip_prefix("paseo_")?;
    (!tool.starts_with('_')).then(|| tool.into())
}

/// Whether the call has the sign of Paseo. A few older names get only its labels.
pub(crate) fn has_sign(name: &str, mcp: Option<&Mcp>) -> bool {
    let tool = mcp.map_or(name, |mcp| &mcp.tool);
    !is_speak(&normalized(tool)) && leaf(name, mcp).is_some()
}

/// The name of a tool behind that of Paseo's server.
fn leaf(name: &str, mcp: Option<&Mcp>) -> Option<String> {
    if let Some(mcp) = mcp {
        return is_paseo(&normalized(&mcp.server)).then(|| normalized(&mcp.tool));
    }
    let name = normalized(name);
    if name.contains("__") {
        let parts: Vec<_> = name.split("__").filter(|part| !part.is_empty()).collect();
        return match &*parts {
            ["mcp", server, tool @ ..] if !tool.is_empty() && is_paseo(server) => {
                Some(tool.join("__"))
            }
            _ => None,
        };
    }
    let (server, tool) = name.split_once('.')?;
    is_paseo(server).then(|| tool.into())
}

fn normalized(name: &str) -> String {
    name.trim().to_lowercase()
}

fn is_paseo(server: &str) -> bool {
    server == "paseo" || server.starts_with("paseo_")
}

/// Its text shows in the chat, so it does not count as a tool.
pub(crate) fn is_speak(name: &str) -> bool {
    let mut words = name.split(|char: char| !char.is_ascii_alphanumeric());
    words.rfind(|word| !word.is_empty()) == Some("speak")
}

/// A tool that a newer daemon has.
fn readable(name: &str) -> String {
    let words = name.split(['.', '_', '-']).filter(|word| !word.is_empty());
    let words: Vec<_> = words.collect();
    capitalized(words.join(" ").trim())
}
