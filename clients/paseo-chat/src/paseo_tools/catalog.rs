//! What is known about each of Paseo's tools.

/// How the chat shows a tool.
pub(super) struct Tool {
    pub(super) name: &'static str,
    /// What the call does.
    pub(super) label: &'static str,
    /// What it did, for sentences about several calls.
    pub(super) done: &'static str,
    pub(super) about: About,
    /// The input that is a text for an agent.
    pub(super) prompt: Option<&'static str>,
    /// Inputs that come first, in this order.
    pub(super) order: &'static [&'static str],
    /// All outputs to show, if it is not everything.
    pub(super) results: Option<&'static [&'static str]>,
}

/// What stands after the label.
pub(super) enum About {
    Nothing,
    /// The first of these inputs that is there.
    First(&'static [&'static str]),
    /// The agent that the call is about.
    Agent,
    FieldOrAgent(&'static str),
    /// The workspace that is made.
    Workspace,
    /// The width and the height.
    Size,
}

impl Tool {
    const NEW: Self = Self {
        name: "",
        label: "",
        done: "",
        about: About::Nothing,
        prompt: None,
        order: &[],
        results: None,
    };
}

const WORKSPACE: &[&str] = &[
    "title",
    "workspaceId",
    "projectId",
    "isolation",
    "path",
    "mode",
    "worktreeSlug",
    "branchName",
    "baseBranch",
    "branch",
    "prNumber",
    "forge",
    "metadata",
];
const AGENT: &[&str] = &[
    "title",
    "agentId",
    "provider",
    "workspaceId",
    "cwd",
    "sessionMode",
    "modeId",
    "background",
    "detached",
    "subscribe",
    "notifyOnFinish",
    "internal",
    "settings",
    "labels",
];
const AUTOMATION: &[&str] = &[
    "name",
    "id",
    "cron",
    "timezone",
    "provider",
    "cwd",
    "isolation",
    "archiveOnFinish",
    "maxRuns",
    "expiresIn",
    "clearExpires",
];
const BROWSER: &[&str] = &[
    "browserId",
    "url",
    "ref",
    "sourceRef",
    "targetRef",
    "value",
    "text",
    "key",
    "button",
    "doubleClick",
    "modifiers",
    "filePaths",
    "fullPage",
    "maxEntries",
    "timeoutMs",
    "deltaX",
    "deltaY",
    "width",
    "height",
    "function",
];
const AUTOMATION_RESULT: &[&str] = &["id", "status", "nextRunAt", "expiresAt"];

pub(super) const TOOLS: [Tool; 71] = [
    Tool {
        name: "create_agent",
        label: "Create agent",
        done: "Created agent",
        about: About::First(&["title", "initialPrompt"]),
        prompt: Some("initialPrompt"),
        order: AGENT,
        results: Some(&[
            "agentId",
            "status",
            "detached",
            "subscribed",
            "currentModeId",
            "cwd",
        ]),
    },
    Tool {
        name: "send_agent_prompt",
        label: "Send message",
        done: "Sent message",
        about: About::First(&["prompt"]),
        prompt: Some("prompt"),
        order: AGENT,
        results: Some(&["status", "subscribed", "lastMessage", "permission"]),
    },
    Tool {
        name: "subscribe_agent",
        label: "Subscribe to agent",
        done: "Subscribed to agent",
        about: About::Agent,
        order: &["agentId", "serverId"],
        ..Tool::NEW
    },
    Tool {
        name: "unsubscribe_agent",
        label: "Unsubscribe from agent",
        done: "Unsubscribed from agent",
        about: About::Agent,
        order: &["agentId", "serverId"],
        ..Tool::NEW
    },
    Tool {
        name: "list_agent_subscriptions",
        label: "List agent subscriptions",
        done: "Listed agent subscriptions",
        ..Tool::NEW
    },
    Tool {
        name: "get_agent_status",
        label: "Check agent",
        done: "Checked agent",
        about: About::Agent,
        order: &["agentId"],
        ..Tool::NEW
    },
    Tool {
        name: "get_agent_activity",
        label: "Read agent activity",
        done: "Read agent activity",
        about: About::Agent,
        order: &["agentId", "limit"],
        ..Tool::NEW
    },
    Tool {
        name: "list_agents",
        label: "List agents",
        done: "Listed agents",
        about: About::First(&["query", "workspaceId", "cwd"]),
        order: &[
            "query",
            "workspaceId",
            "cwd",
            "statuses",
            "labels",
            "includeArchived",
            "includeBackground",
            "limit",
            "serverId",
        ],
        ..Tool::NEW
    },
    Tool {
        name: "update_agent",
        label: "Update agent",
        done: "Updated agent",
        about: About::FieldOrAgent("name"),
        order: AGENT,
        ..Tool::NEW
    },
    Tool {
        name: "set_agent_mode",
        label: "Set agent mode",
        done: "Set agent mode",
        about: About::First(&["modeId"]),
        order: &["agentId", "modeId"],
        ..Tool::NEW
    },
    Tool {
        name: "cancel_agent",
        label: "Cancel agent",
        done: "Canceled agent",
        about: About::Agent,
        order: &["agentId"],
        ..Tool::NEW
    },
    Tool {
        name: "archive_agent",
        label: "Archive agent",
        done: "Archived agent",
        about: About::Agent,
        order: &["agentId"],
        ..Tool::NEW
    },
    Tool {
        name: "kill_agent",
        label: "Kill agent",
        done: "Killed agent",
        about: About::Agent,
        order: &["agentId"],
        ..Tool::NEW
    },
    Tool {
        name: "list_pending_permissions",
        label: "List permissions",
        done: "Listed permissions",
        ..Tool::NEW
    },
    Tool {
        name: "respond_to_permission",
        label: "Respond to permission",
        done: "Responded to permission",
        about: About::Agent,
        order: &["agentId", "requestId", "response"],
        ..Tool::NEW
    },
    Tool {
        name: "create_workspace",
        label: "Create workspace",
        done: "Created workspace",
        about: About::Workspace,
        order: WORKSPACE,
        results: Some(&["workspaceId", "projectId"]),
        ..Tool::NEW
    },
    Tool {
        name: "list_hosts",
        label: "List hosts",
        done: "Listed hosts",
        ..Tool::NEW
    },
    Tool {
        name: "list_workspaces",
        label: "List workspaces",
        done: "Listed workspaces",
        about: About::First(&["query", "projectId", "cwd"]),
        order: &[
            "query",
            "projectId",
            "cwd",
            "includeBackground",
            "limit",
            "serverId",
        ],
        ..Tool::NEW
    },
    Tool {
        name: "inspect_workspace",
        label: "Inspect workspace",
        done: "Inspected workspace",
        about: About::First(&["workspaceId"]),
        order: &["workspaceId", "serverId"],
        ..Tool::NEW
    },
    Tool {
        name: "rename_workspace",
        label: "Rename workspace",
        done: "Renamed workspace",
        about: About::First(&["title"]),
        order: &["title", "workspaceId"],
        ..Tool::NEW
    },
    Tool {
        name: "update_workspace",
        label: "Update workspace",
        done: "Updated workspace",
        about: About::First(&["title", "workspaceId"]),
        order: &["title", "workspaceId", "metadata"],
        ..Tool::NEW
    },
    Tool {
        name: "archive_workspace",
        label: "Archive workspace",
        done: "Archived workspace",
        about: About::First(&["workspaceId"]),
        order: &["workspaceId"],
        results: Some(&["workspaceId", "archivedAgentIds", "removedDirectory"]),
        ..Tool::NEW
    },
    Tool {
        name: "list_workspace_scripts",
        label: "List scripts",
        done: "Listed scripts",
        order: &["workspaceId"],
        ..Tool::NEW
    },
    Tool {
        name: "start_workspace_script",
        label: "Start script",
        done: "Started script",
        about: About::First(&["scriptName"]),
        order: &["workspaceId", "scriptName"],
        ..Tool::NEW
    },
    Tool {
        name: "stop_workspace_script",
        label: "Stop script",
        done: "Stopped script",
        about: About::First(&["scriptName"]),
        order: &["workspaceId", "scriptName"],
        ..Tool::NEW
    },
    Tool {
        name: "create_terminal",
        label: "Create terminal",
        done: "Created terminal",
        about: About::First(&["name", "command"]),
        order: &["cwd", "workspaceId", "name", "command"],
        ..Tool::NEW
    },
    Tool {
        name: "list_terminals",
        label: "List terminals",
        done: "Listed terminals",
        order: &["cwd", "all"],
        ..Tool::NEW
    },
    Tool {
        name: "capture_terminal",
        label: "Read terminal",
        done: "Read terminal",
        about: About::First(&["terminalId"]),
        order: &["terminalId", "lines"],
        ..Tool::NEW
    },
    Tool {
        name: "send_terminal_keys",
        label: "Send keys",
        done: "Sent keys",
        about: About::First(&["keys"]),
        order: &["terminalId", "keys", "literal"],
        ..Tool::NEW
    },
    Tool {
        name: "kill_terminal",
        label: "Kill terminal",
        done: "Killed terminal",
        about: About::First(&["terminalId"]),
        order: &["terminalId"],
        ..Tool::NEW
    },
    Tool {
        name: "subscribe_change_request",
        label: "Watch change request",
        done: "Watching change request",
        about: About::First(&["url"]),
        ..Tool::NEW
    },
    Tool {
        name: "unsubscribe_change_request",
        label: "Stop watching change request",
        done: "Stopped watching change request",
        about: About::First(&["url"]),
        ..Tool::NEW
    },
    Tool {
        name: "change_request_update",
        label: "Change request update",
        done: "Change request update",
        ..Tool::NEW
    },
    Tool {
        name: "create_schedule",
        label: "Create schedule",
        done: "Created schedule",
        about: About::First(&["name", "cron"]),
        prompt: Some("prompt"),
        order: AUTOMATION,
        results: Some(AUTOMATION_RESULT),
    },
    Tool {
        name: "create_heartbeat",
        label: "Create heartbeat",
        done: "Created heartbeat",
        about: About::First(&["name", "cron"]),
        prompt: Some("prompt"),
        order: AUTOMATION,
        results: Some(AUTOMATION_RESULT),
    },
    Tool {
        name: "update_schedule",
        label: "Update schedule",
        done: "Updated schedule",
        about: About::First(&["name", "id"]),
        prompt: Some("prompt"),
        order: AUTOMATION,
        ..Tool::NEW
    },
    Tool {
        name: "list_schedules",
        label: "List schedules",
        done: "Listed schedules",
        ..Tool::NEW
    },
    Tool {
        name: "inspect_schedule",
        label: "Inspect schedule",
        done: "Inspected schedule",
        about: About::First(&["id"]),
        order: &["id"],
        ..Tool::NEW
    },
    Tool {
        name: "schedule_logs",
        label: "Read schedule logs",
        done: "Read schedule logs",
        about: About::First(&["id"]),
        order: &["id"],
        ..Tool::NEW
    },
    Tool {
        name: "run_schedule_once",
        label: "Run schedule",
        done: "Ran schedule",
        about: About::First(&["id"]),
        order: &["id"],
        ..Tool::NEW
    },
    Tool {
        name: "pause_schedule",
        label: "Pause schedule",
        done: "Paused schedule",
        about: About::First(&["id"]),
        order: &["id"],
        ..Tool::NEW
    },
    Tool {
        name: "resume_schedule",
        label: "Resume schedule",
        done: "Resumed schedule",
        about: About::First(&["id"]),
        order: &["id"],
        ..Tool::NEW
    },
    Tool {
        name: "delete_schedule",
        label: "Delete schedule",
        done: "Deleted schedule",
        about: About::First(&["id"]),
        order: &["id"],
        ..Tool::NEW
    },
    Tool {
        name: "delete_heartbeat",
        label: "Delete heartbeat",
        done: "Deleted heartbeat",
        about: About::First(&["id"]),
        order: &["id"],
        ..Tool::NEW
    },
    Tool {
        name: "list_providers",
        label: "List providers",
        done: "Listed providers",
        ..Tool::NEW
    },
    Tool {
        name: "list_models",
        label: "List models",
        done: "Listed models",
        about: About::First(&["provider"]),
        order: &["provider"],
        ..Tool::NEW
    },
    Tool {
        name: "list_profiles",
        label: "List profiles",
        done: "Listed profiles",
        ..Tool::NEW
    },
    Tool {
        name: "inspect_provider",
        label: "Inspect provider",
        done: "Inspected provider",
        about: About::First(&["provider"]),
        order: &["provider", "cwd", "settings"],
        ..Tool::NEW
    },
    Tool {
        name: "browser_list_hosts",
        label: "List browser hosts",
        done: "Listed browser hosts",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_list_tabs",
        label: "List browser tabs",
        done: "Listed browser tabs",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_new_tab",
        label: "Open browser tab",
        done: "Opened browser tab",
        about: About::First(&["url"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_close_tab",
        label: "Close browser tab",
        done: "Closed browser tab",
        about: About::First(&["browserId"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_navigate",
        label: "Navigate",
        done: "Navigated",
        about: About::First(&["url"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_back",
        label: "Go back",
        done: "Went back",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_forward",
        label: "Go forward",
        done: "Went forward",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_reload",
        label: "Reload page",
        done: "Reloaded page",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_snapshot",
        label: "Snapshot page",
        done: "Snapshotted page",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_screenshot",
        label: "Take screenshot",
        done: "Took screenshot",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_click",
        label: "Click element",
        done: "Clicked element",
        about: About::First(&["ref"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_hover",
        label: "Hover element",
        done: "Hovered element",
        about: About::First(&["ref"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_drag",
        label: "Drag element",
        done: "Dragged element",
        about: About::First(&["sourceRef"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_fill",
        label: "Fill field",
        done: "Filled field",
        about: About::First(&["ref"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_select",
        label: "Select option",
        done: "Selected option",
        about: About::First(&["value", "ref"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_type",
        label: "Type text",
        done: "Typed text",
        about: About::First(&["text"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_keypress",
        label: "Press key",
        done: "Pressed key",
        about: About::First(&["key"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_upload",
        label: "Upload files",
        done: "Uploaded files",
        about: About::First(&["filePaths"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_wait",
        label: "Wait for page",
        done: "Waited for page",
        about: About::First(&["text", "url"]),
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_scroll",
        label: "Scroll page",
        done: "Scrolled page",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_resize",
        label: "Resize browser",
        done: "Resized browser",
        about: About::Size,
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_logs",
        label: "Read browser logs",
        done: "Read browser logs",
        order: BROWSER,
        ..Tool::NEW
    },
    Tool {
        name: "browser_evaluate",
        label: "Run JavaScript",
        done: "Ran JavaScript",
        about: About::First(&["function"]),
        order: BROWSER,
        ..Tool::NEW
    },
];
