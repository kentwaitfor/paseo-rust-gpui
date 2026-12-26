//! The names of the parts, which are Paseo's test IDs.

use paseo_ui::names::Name;

pub const FIRST: Name = Name::new("workspace-open-in-editor-primary");
pub const ARROW: Name = Name::new("workspace-open-in-editor-caret");
pub const MENU: Name = Name::new("workspace-open-in-editor-menu");
/// Not in Paseo, where it has only a label.
pub const OPENING: Name = Name::new("workspace-open-in-editor-spinner");

/// By the ID of a program or of a kind of host.
pub fn item(id: &str) -> Name {
    Name::of("workspace-open-in-editor-item", id)
}
