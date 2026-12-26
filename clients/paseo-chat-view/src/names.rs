//! The names of the elements of a chat. They are Paseo's test IDs.

use paseo_ui::names::Name;
pub use paseo_ui::names::{SCROLLBAR, SCROLLBAR_GRAB};

pub const CHAT: Name = Name::new("agent-chat-scroll");
pub const OLDER: Name = Name::new("older-history-slot");
pub const OLDER_SPINNER: Name = Name::new("load-older-history-spinner");
/// Not in Paseo, where it has only a text.
pub const OLDER_RETRY: Name = Name::new("load-older-history-retry");
pub const FIRST_FILL: Name = Name::new("agent-initial-fill");
pub const TO_END: Name = Name::new("scroll-to-bottom-button");
pub const WORKING: Name = Name::new("turn-working-indicator");
pub const WORKING_ELAPSED: Name = Name::new("turn-working-elapsed");
/// Not in Paseo, where it has only a text.
pub const EMPTY: Name = Name::new("agent-chat-empty");

/// In Paseo, all prompts have the same name, and so on. Here the ID of the item follows it.
pub fn prompt(id: &str) -> Name {
    Name::of("user-message", id)
}

/// Not in Paseo, where it has none.
pub fn sender(id: &str) -> Name {
    of_prompt("sender", id)
}

pub fn reply(id: &str) -> Name {
    Name::of("assistant-message", id)
}

pub fn capped(id: &str) -> Name {
    Name::of("assistant-message-capped-notice", id)
}

pub fn footer(id: &str) -> Name {
    Name::of("turn-footer", id)
}

pub(crate) fn of_prompt(part: &str, id: &str) -> Name {
    Name::of(&format!("user-message-{part}"), id)
}

pub fn copy_prompt(id: &str) -> Name {
    of_prompt("copy", id)
}

/// The button that goes back to before a message.
pub fn rewind(id: &str) -> Name {
    Name::of("rewind-menu-trigger", id)
}

pub const REWIND_MENU: Name = Name::new("rewind-menu-content");
pub const REWIND_CONVERSATION: Name = Name::new("rewind-menu-conversation");
pub const REWIND_FILES: Name = Name::new("rewind-menu-files");
pub const REWIND_BOTH: Name = Name::new("rewind-menu-both");

pub fn copy_turn(id: &str) -> Name {
    Name::of("turn-footer-copy", id)
}

/// The button that goes on from a turn in another chat.
pub fn fork(id: &str) -> Name {
    Name::of("assistant-fork-menu-trigger", id)
}

/// The same for the turn that runs.
pub const FORK_RUNNING: Name = Name::new("assistant-fork-menu-trigger");
pub const FORK_MENU: Name = Name::new("assistant-fork-menu-content");
pub const FORK_IN_TAB: Name = Name::new("assistant-fork-menu-new-tab");
pub const FORK_IN_WORKSPACE: Name = Name::new("assistant-fork-menu-new-workspace");

/// The button for the numbers of a turn.
pub fn turn_stats(id: &str) -> Name {
    Name::of("turn-metrics-trigger", id)
}

/// The numbers themselves.
pub const TURN_STATS: Name = Name::new("turn-metrics-details");

pub fn prompt_time(id: &str) -> Name {
    of_prompt("timestamp", id)
}

pub fn turn_time(id: &str) -> Name {
    Name::of("turn-footer-timing-label", id)
}

pub fn more(id: &str) -> Name {
    of_prompt("more", id)
}

/// Of a tool call or a thought.
pub fn call(id: &str) -> Name {
    Name::of("tool-call-badge", id)
}

/// Of several calls that show as one line.
pub fn group(id: &str) -> Name {
    Name::of("tool-call-group", id)
}

/// What a phone shows of a group.
pub const GROUP_SHEET: Name = Name::new("tool-call-group-sheet");
pub const GROUP_SHEET_CLOSE: Name = Name::new("tool-call-group-sheet-close");

/// What a phone shows of a call. In Paseo it has no name.
pub const CALL_SHEET: Name = Name::new("tool-call-sheet");
pub const CALL_SHEET_CLOSE: Name = Name::new("tool-call-sheet-close");

/// Of the line that stands for a whole turn.
pub fn turn(id: &str) -> Name {
    Name::of("turn-summary", id)
}

/// Not in Paseo, where it has no name.
pub fn tasks(id: &str) -> Name {
    Name::of("task-list", id)
}

/// What opens and closes it. In Paseo it has no name.
pub fn toggle(badge: &Name) -> Name {
    Name::of(badge.as_str(), "toggle")
}

/// What it shows when it is open. In Paseo it has no name.
pub fn details(badge: &Name) -> Name {
    Name::of(badge.as_str(), "details")
}

pub(crate) fn code(badge: &Name, section: usize) -> Name {
    Name::of(details(badge).as_str(), section)
}

pub fn open_file(badge: &Name) -> Name {
    Name::of("tool-call-open-file", badge.as_str())
}

pub fn spoken(id: &str) -> Name {
    Name::of("speak-message", id)
}

/// Not in Paseo, where it has no name.
pub fn notice(id: &str) -> Name {
    Name::of("notification", id)
}

/// Not in Paseo, where it has no name.
pub fn compaction(id: &str) -> Name {
    Name::of("compaction-marker", id)
}

pub(crate) const COMPACTING: Name = Name::new("compaction-spinner");

pub fn switch(id: &str) -> Name {
    Name::of("provider-switch-marker", id)
}

pub fn switch_toggle(id: &str) -> Name {
    Name::of("provider-switch-marker-toggle", id)
}

pub fn switch_details(id: &str) -> Name {
    Name::of("provider-switch-marker-details", id)
}

/// Of what the agent asks before it does something. Only a plan's has a name in Paseo.
pub fn approval(request: &str) -> Name {
    Name::of("permission-plan-card", request)
}

/// What opens and closes the plan. In Paseo it has no name.
/// A plan in the chat that needs no answer any more.
pub fn plan(id: &str) -> Name {
    Name::of("timeline-plan-card", id)
}

pub fn plan_toggle(request: &str) -> Name {
    Name::of("permission-plan-toggle", request)
}

pub fn approval_question(request: &str) -> Name {
    Name::of("permission-request-question", request)
}

/// Of a button there. `action` is its ID.
pub fn approval_action(request: &str, action: &str) -> Name {
    Name::of("permission-request-action", format!("{request}-{action}"))
}

/// Of the card with an agent's questions.
pub fn questions(request: &str) -> Name {
    Name::of("question-form-card", request)
}

fn of_questions(part: &str, request: &str) -> Name {
    Name::of(&format!("question-form-{part}"), request)
}

pub fn questions_row(request: &str) -> Name {
    of_questions("question-nav", request)
}

/// Not in Paseo, where the bar has only labels. The same for the next two.
pub const FIND: Name = Name::new("chat-find");
pub const FIND_FAILURE: Name = Name::new("chat-find-failure");
pub const FIND_RETRY: Name = Name::new("chat-find-retry");

pub const OUTLINE: Name = Name::new("chat-outline-rail");
pub const OUTLINE_PREVIEW: Name = Name::new("chat-outline-preview");
pub const OUTLINE_LIST: Name = Name::new("chat-outline-list");

/// Of the tick for one prompt.
pub fn outline_tick(seq: i64) -> Name {
    Name::of("chat-outline-tick", seq.to_string())
}

/// Of a tick for several prompts, counted from the first one.
pub fn outline_ticks(tick: usize) -> Name {
    Name::of("chat-outline-range-tick", tick.to_string())
}

pub fn outline_row(seq: i64) -> Name {
    Name::of("chat-outline-list-row", seq.to_string())
}

/// Of the button that goes to a question.
pub fn go_to_question(request: &str, question: usize) -> Name {
    of_questions("question-nav", &format!("{request}-{}", question + 1))
}

pub fn questions_body(request: &str) -> Name {
    of_questions("body", request)
}

pub fn current_question(request: &str) -> Name {
    of_questions("current-question", request)
}

/// Not in Paseo, where it has no name.
pub fn choice(request: &str, choice: usize) -> Name {
    of_questions("option", &format!("{request}-{choice}"))
}

pub(crate) fn preview(choice: &Name) -> Name {
    Name::of("question-form-option-preview", choice.as_str())
}

/// Not in Paseo, where it has no name.
pub fn own_answer(request: &str) -> Name {
    of_questions("other", request)
}

pub fn dismiss_questions(request: &str) -> Name {
    of_questions("dismiss", request)
}

pub fn go_on(request: &str) -> Name {
    of_questions("primary-action", request)
}

/// Not in Paseo, where it has no name.
pub fn questions_error(request: &str) -> Name {
    of_questions("error", request)
}
