//! The names of the elements of a chat. They are Paseo's test IDs.

use paseo_ui::names::Name;

pub const CHAT: Name = Name::new("agent-chat-scroll");
pub const OLDER: Name = Name::new("older-history-slot");
pub const OLDER_SPINNER: Name = Name::new("load-older-history-spinner");
/// Not in Paseo, where it has only a text.
pub const OLDER_RETRY: Name = Name::new("load-older-history-retry");
pub const FIRST_FILL: Name = Name::new("agent-initial-fill");
pub const TO_END: Name = Name::new("scroll-to-bottom-button");
pub const SCROLLBAR: Name = Name::new("workspace-overlay-scrollbar");
pub const SCROLLBAR_GRAB: Name = Name::new("workspace-overlay-scrollbar-grab");
pub const WORKING: Name = Name::new("turn-working-indicator");
pub const WORKING_ELAPSED: Name = Name::new("turn-working-elapsed");
/// Not in Paseo, where it has only a text.
pub const EMPTY: Name = Name::new("agent-chat-empty");

/// In Paseo, all prompts have the same name, and so on. Here the ID of the item follows it.
pub fn prompt(id: &str) -> Name {
    Name::of("user-message", id)
}

pub fn reply(id: &str) -> Name {
    Name::of("assistant-message", id)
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

pub fn copy_turn(id: &str) -> Name {
    Name::of("turn-footer-copy", id)
}

pub fn prompt_time(id: &str) -> Name {
    of_prompt("timestamp", id)
}

pub fn turn_time(id: &str) -> Name {
    Name::of("turn-footer-timing-label", id)
}

pub fn more(id: &str) -> Name {
    of_prompt("more", id)
}
