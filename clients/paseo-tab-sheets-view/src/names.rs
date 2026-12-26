//! The names of what is drawn here. They are Paseo's test IDs.

use paseo_ui::names::Name;
use paseo_workspaces::Subject;
use paseo_workspaces_view::names::tab;

pub use paseo_ui::names::{SHEET_BACK as BACK, SHEET_CLOSE as CLOSE};
pub use paseo_ui::names::{TAB_BODY as BODY, TAB_HEADER as HEADER};

pub const OPEN_AS_TAB: Name = Name::new("sheet-tab-open-as-tab");
pub const FILE_MENU: Name = Name::new("sheet-file-menu");
pub const FILE_MENU_BUTTON: Name = Name::new("sheet-file-menu-trigger");

/// Not in Paseo, where they have no name.
pub fn sheet(subject: &Subject) -> Name {
    Name::of("sheet-tab", tab(subject).as_str())
}
