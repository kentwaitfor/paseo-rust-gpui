//! The tools that Paseo gives to agents.

use std::borrow::Cow;

use paseo_protocol::AgentPermissionRequestPayloadMcp as Mcp;

use crate::work::capitalized;

/// What a call did, such as "Created agent", if it was one of Paseo's tools.
pub(crate) fn action(name: &str, mcp: Option<&Mcp>) -> Option<Cow<'static, str>> {
    let name = own_name(name, mcp).filter(|name| !name.is_empty())?;
    let known = ACTIONS.iter().find(|(tool, _)| *tool == name);
    Some(known.map_or_else(
        || Cow::Owned(readable(&name)),
        |(_, action)| Cow::Borrowed(*action),
    ))
}

/// The name of one of Paseo's tools, without that of the server.
fn own_name(name: &str, mcp: Option<&Mcp>) -> Option<String> {
    let normalized = |name: &str| name.trim().to_lowercase();
    if let Some(mcp) = mcp {
        let tool = normalized(&mcp.tool);
        return (!is_speak(&tool) && is_paseo(&normalized(&mcp.server))).then_some(tool);
    }
    let name = normalized(name);
    let named = if is_speak(&name) {
        None
    } else if name.contains("__") {
        let parts: Vec<_> = name.split("__").filter(|part| !part.is_empty()).collect();
        match &*parts {
            ["mcp", server, tool @ ..] if !tool.is_empty() && is_paseo(server) => {
                Some(tool.join("__"))
            }
            _ => None,
        }
    } else {
        let server_and_tool = name.split_once('.');
        server_and_tool
            .filter(|(server, _)| is_paseo(server))
            .map(|(_, tool)| tool.into())
    };
    named.or_else(|| {
        let tool = name.strip_prefix("paseo_")?;
        (!tool.starts_with('_')).then(|| tool.into())
    })
}

fn is_paseo(server: &str) -> bool {
    server == "paseo" || server.starts_with("paseo_")
}

/// Its text shows in the chat, so it does not count as a tool.
fn is_speak(name: &str) -> bool {
    let mut words = name.split(|char: char| !char.is_ascii_alphanumeric());
    words.rfind(|word| !word.is_empty()) == Some("speak")
}

/// A tool that a newer daemon has.
fn readable(name: &str) -> String {
    let words = name.split(['.', '_', '-']).filter(|word| !word.is_empty());
    let words: Vec<_> = words.collect();
    capitalized(words.join(" ").trim())
}

const ACTIONS: [(&str, &str); 71] = [
    ("create_agent", "Created agent"),
    ("send_agent_prompt", "Sent message"),
    ("subscribe_agent", "Subscribed to agent"),
    ("unsubscribe_agent", "Unsubscribed from agent"),
    ("list_agent_subscriptions", "Listed agent subscriptions"),
    ("get_agent_status", "Checked agent"),
    ("get_agent_activity", "Read agent activity"),
    ("list_agents", "Listed agents"),
    ("update_agent", "Updated agent"),
    ("set_agent_mode", "Set agent mode"),
    ("cancel_agent", "Canceled agent"),
    ("archive_agent", "Archived agent"),
    ("kill_agent", "Killed agent"),
    ("list_pending_permissions", "Listed permissions"),
    ("respond_to_permission", "Responded to permission"),
    ("create_workspace", "Created workspace"),
    ("list_hosts", "Listed hosts"),
    ("list_workspaces", "Listed workspaces"),
    ("inspect_workspace", "Inspected workspace"),
    ("rename_workspace", "Renamed workspace"),
    ("update_workspace", "Updated workspace"),
    ("archive_workspace", "Archived workspace"),
    ("list_workspace_scripts", "Listed scripts"),
    ("start_workspace_script", "Started script"),
    ("stop_workspace_script", "Stopped script"),
    ("create_terminal", "Created terminal"),
    ("list_terminals", "Listed terminals"),
    ("capture_terminal", "Read terminal"),
    ("send_terminal_keys", "Sent keys"),
    ("kill_terminal", "Killed terminal"),
    ("subscribe_change_request", "Watching change request"),
    (
        "unsubscribe_change_request",
        "Stopped watching change request",
    ),
    ("change_request_update", "Change request update"),
    ("create_schedule", "Created schedule"),
    ("create_heartbeat", "Created heartbeat"),
    ("update_schedule", "Updated schedule"),
    ("list_schedules", "Listed schedules"),
    ("inspect_schedule", "Inspected schedule"),
    ("schedule_logs", "Read schedule logs"),
    ("run_schedule_once", "Ran schedule"),
    ("pause_schedule", "Paused schedule"),
    ("resume_schedule", "Resumed schedule"),
    ("delete_schedule", "Deleted schedule"),
    ("delete_heartbeat", "Deleted heartbeat"),
    ("list_providers", "Listed providers"),
    ("list_models", "Listed models"),
    ("list_profiles", "Listed profiles"),
    ("inspect_provider", "Inspected provider"),
    ("browser_list_hosts", "Listed browser hosts"),
    ("browser_list_tabs", "Listed browser tabs"),
    ("browser_new_tab", "Opened browser tab"),
    ("browser_close_tab", "Closed browser tab"),
    ("browser_navigate", "Navigated"),
    ("browser_back", "Went back"),
    ("browser_forward", "Went forward"),
    ("browser_reload", "Reloaded page"),
    ("browser_snapshot", "Snapshotted page"),
    ("browser_screenshot", "Took screenshot"),
    ("browser_click", "Clicked element"),
    ("browser_hover", "Hovered element"),
    ("browser_drag", "Dragged element"),
    ("browser_fill", "Filled field"),
    ("browser_select", "Selected option"),
    ("browser_type", "Typed text"),
    ("browser_keypress", "Pressed key"),
    ("browser_upload", "Uploaded files"),
    ("browser_wait", "Waited for page"),
    ("browser_scroll", "Scrolled page"),
    ("browser_resize", "Resized browser"),
    ("browser_logs", "Read browser logs"),
    ("browser_evaluate", "Ran JavaScript"),
];
