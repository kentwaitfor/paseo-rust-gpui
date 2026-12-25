//! Tool calls. One call is one row, from its start to its end.

use std::sync::Arc;

use paseo_protocol::{
    AgentPermissionRequestPayloadDetail as Detail,
    AgentPermissionRequestPayloadDetailUnknown as UnknownDetail,
    AgentPermissionRequestPayloadDetailUnknownInput as Unknown,
    AgentTimelineItemPayloadOption as Call, AgentTimelineItemPayloadOptionFailedError as Failure,
};
use serde_json::{Map, Value};

use super::reduce::{Lane, Step};
use super::row::{Content, Position, Row, Time, ToolCall, ToolStatus, advanced};
use super::tasks;
use super::text::encode_uri_component;

pub(super) fn append(
    rows: &mut Lane,
    provider: &str,
    call: &Call,
    turn: Option<&str>,
    step: Step<'_>,
) {
    let call = call_of(provider, call);
    let name = tasks::plain_name(&call.name);
    let input = match &call.detail {
        Detail::Unknown(detail) => serde_json::to_value(&detail.input).ok(),
        _ => None,
    };
    if let Some(tasks) = tasks::tasks_of_call(&name, input.as_ref()) {
        return tasks::append(rows, provider, tasks, step);
    }
    let about_tasks = [
        "todowrite",
        "todo_write",
        "taskcreate",
        "taskupdate",
        "tasklist",
    ];
    if provider == "claude" && about_tasks.contains(&&*name) {
        return;
    }
    if let Some(row) = rows.iter_mut().find(|row| row.is_call(&call.call_id, turn)) {
        if let Some(merged) = merge_if_new(row, &call, step.time, step.position) {
            *row = Arc::new(merged);
        }
        return;
    }
    let id = match turn {
        Some(turn) => {
            let [turn, call] = [turn, &call.call_id].map(encode_uri_component);
            format!("agent_tool_turn:{turn}/{call}")
        }
        None => format!("agent_tool_{}", call.call_id),
    };
    let content = Content::ToolCall(Box::new(call));
    rows.push(Arc::new(Row::new(id, step.time, step.position, content)));
}

fn call_of(provider: &str, call: &Call) -> ToolCall {
    macro_rules! call {
        ($call:ident, $status:expr) => {
            ToolCall {
                provider: provider.into(),
                call_id: $call.call_id.clone(),
                name: $call.name.clone(),
                mcp: $call.mcp.clone(),
                status: $status,
                detail: $call.detail.clone(),
                metadata: $call.metadata.clone().map(|all| all.into_iter().collect()),
                agent_message: $call.agent_message.clone(),
            }
        };
    }
    match call {
        Call::Running(call) => call!(call, ToolStatus::Running),
        Call::Completed(call) => call!(call, ToolStatus::Completed),
        Call::Failed(call) => call!(call, ToolStatus::Failed(call.error.clone())),
        Call::Canceled(call) => call!(call, ToolStatus::Canceled),
    }
}

/// The row after an update of its call. What an update leaves out stays.
pub(super) fn merge(own: &Row, new: &ToolCall, time: Time, position: Option<&Position>) -> Row {
    merged(own, new, time, position).map_or_else(|| own.clone(), |(row, _)| row)
}

/// `None` if the update says nothing new. Then the row also keeps its time.
fn merge_if_new(own: &Row, new: &ToolCall, time: Time, at: Option<&Position>) -> Option<Row> {
    let (row, is_new) = merged(own, new, time, at)?;
    is_new.then_some(row)
}

/// With whether it is new for the original, which does not look at messages between agents. `None`
/// if the row has no call.
fn merged(own: &Row, new: &ToolCall, time: Time, at: Option<&Position>) -> Option<(Row, bool)> {
    let old = own.tool_call()?;
    let status = merge_status(&old.status, &new.status);
    let detail = merge_detail(&old.detail, &new.detail);
    let metadata = merge_metadata(old.metadata.as_ref(), new.metadata.as_ref());
    let position = advanced(own.position.as_ref(), at);
    let is_same = detail.is_none()
        && metadata.is_none()
        && position == own.position
        && !is_new_status(&old.status, &new.status)
        && old.provider == new.provider
        && old.name == new.name
        && (new.mcp.is_none() || new.mcp == old.mcp);
    let call = ToolCall {
        provider: new.provider.clone(),
        call_id: new.call_id.clone(),
        name: new.name.clone(),
        mcp: new.mcp.clone().or_else(|| old.mcp.clone()),
        status,
        detail: detail.unwrap_or_else(|| old.detail.clone()),
        metadata: metadata.or_else(|| old.metadata.clone()),
        agent_message: new
            .agent_message
            .clone()
            .or_else(|| old.agent_message.clone()),
    };
    let row = Row {
        time,
        position,
        content: Content::ToolCall(Box::new(call)),
        ..own.clone()
    };
    Some((row, !is_same))
}

/// A call that ended does not run again, and a failure stays one.
fn merge_status(old: &ToolStatus, new: &ToolStatus) -> ToolStatus {
    use ToolStatus::{Canceled, Completed, Failed, Running};
    match (old, new) {
        (_, Failed(_)) => new.clone(),
        (Failed(_) | Canceled, _) | (Completed, Canceled) => old.clone(),
        (_, Canceled) => Canceled,
        (Completed, _) | (_, Completed) => Completed,
        (Running, Running) => Running,
    }
}

fn is_new_status(old: &ToolStatus, new: &ToolStatus) -> bool {
    match (old, new) {
        // Two objects from two messages are never the same in the original.
        (ToolStatus::Failed(old), ToolStatus::Failed(new)) => {
            old != new || matches!(new, Failure::List(_) | Failure::Option(_))
        }
        (old, new) => merge_status(old, new) != *old,
    }
}

/// Whether two values from different messages are the same for JavaScript: never for a list or an
/// object, even with the same content.
fn is_same(old: Option<&Value>, new: &Value) -> bool {
    old == Some(new) && !new.is_object() && !new.is_array()
}

/// `None` if nothing is new.
fn merge_fields(old: &Map<String, Value>, new: Map<String, Value>) -> Option<Map<String, Value>> {
    if new
        .iter()
        .all(|(name, value)| is_same(old.get(name), value))
    {
        return None;
    }
    let mut merged = old.clone();
    merged.extend(new);
    Some(merged)
}

fn merge_metadata(
    old: Option<&Map<String, Value>>,
    new: Option<&Map<String, Value>>,
) -> Option<Map<String, Value>> {
    match (old, new?) {
        (Some(old), new) => merge_fields(old, new.clone()),
        (None, new) => Some(new.clone()),
    }
}

fn merge_detail(old: &Detail, new: &Detail) -> Option<Detail> {
    match (old, new) {
        (Detail::Unknown(old), Detail::Unknown(new)) => {
            let input = merge_unknown(&old.input, &new.input);
            let output = merge_unknown(&old.output, &new.output);
            if input.is_none() && output.is_none() {
                return None;
            }
            Some(Detail::Unknown(Box::new(UnknownDetail {
                r#type: old.r#type,
                input: input.unwrap_or_else(|| old.input.clone()),
                output: output.unwrap_or_else(|| old.output.clone()),
            })))
        }
        (_, Detail::Unknown(_)) => None,
        (old, new) if std::mem::discriminant(old) == std::mem::discriminant(new) => {
            let fields = |detail| match serde_json::to_value(detail) {
                Ok(Value::Object(fields)) => fields,
                _ => Map::new(),
            };
            let merged = merge_fields(&fields(old), fields(new))?;
            serde_json::from_value(Value::Object(merged)).ok()
        }
        _ => Some(new.clone()),
    }
}

/// `None` if the old value stays: when the new one is nothing, or says less than an object did.
fn merge_unknown(old: &Unknown, new: &Unknown) -> Option<Unknown> {
    let is_filled =
        |value: &Unknown| matches!(value, Unknown::Option(all) if !all.extra.is_empty());
    let is_plain = !matches!(new, Unknown::List(_) | Unknown::Option(_));
    let stays = matches!(new, Unknown::Null(()))
        || !is_filled(new) && is_filled(old)
        || is_plain && new == old;
    (!stays).then(|| new.clone())
}
