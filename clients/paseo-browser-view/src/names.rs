//! The names of what is drawn here. Paseo has only one for the page, and labels for the rest.

use paseo_browser::BrowserId;
use paseo_ui::names::Name;

pub const BACK: Name = Name::new("browser-back");
pub const FORWARD: Name = Name::new("browser-forward");
pub const REFRESH: Name = Name::new("browser-refresh");
pub const ADDRESS: Name = Name::new("browser-url");
pub const DEVICES: Name = Name::new("browser-device-size");
pub const DEVICE_MENU: Name = Name::new("browser-device-size-menu");
pub const TOOLS: Name = Name::new("browser-dev-tools");
/// Paseo calls these two "Annotate element" and "Screenshot element".
pub const PICK: Name = Name::new("browser-annotate-element");
pub const PICTURE: Name = Name::new("browser-screenshot-element");
/// Where the person says something about an element.
pub const CARD: Name = Name::new("browser-element-card");
pub const CLOSE_CARD: Name = Name::new("browser-element-close");
/// What the element is.
pub const ELEMENT: Name = Name::new("browser-element-label");
pub const COMMENT: Name = Name::new("browser-element-comment");
pub const COMMENT_FRAME: Name = Name::new("browser-element-comment-frame");
pub const CANCEL_CARD: Name = Name::new("browser-element-cancel");
pub const ATTACH: Name = Name::new("browser-element-attach");
/// The one that opens in the page.
pub const PAGE_MENU: Name = Name::new("browser-page-menu");
pub const ERROR: Name = Name::new("browser-error");
pub const TROUBLE: Name = Name::new("browser-unavailable");
pub const START_AGAIN: Name = Name::new("browser-start-again");

pub fn page(id: &BrowserId) -> Name {
    Name::of("browser-webview-clip", id)
}

/// `index` is its place in the menu.
pub fn page_menu_item(index: usize) -> Name {
    Name::of("browser-page-menu", index)
}

/// `index` is its place among [`paseo_browser::DEVICES`].
pub fn device(index: usize) -> Name {
    Name::of("browser-device-size", index)
}
