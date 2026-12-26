//! What draws the page.

use std::rc::Rc;

use gpui::{AnyElement, App, Window};

use crate::document::Document;

#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_os = "ios")]
mod dialogs;
#[cfg(target_os = "ios")]
mod phone;
#[cfg(target_os = "ios")]
mod web_kit;
#[cfg(target_os = "ios")]
mod web_view;

/// The part of a system that draws web pages. It goes away when it is dropped.
pub trait Page {
    /// Starts anew with a document.
    fn load(&self, document: &Document);

    /// Shows it where this is, and fills the parent.
    fn element(self: Rc<Self>) -> AnyElement;
}

/// `None` if there is none here. The page belongs to this window.
#[expect(
    unused_variables,
    reason = "each system needs something else of the window"
)]
pub(crate) fn of_this_system(window: &mut Window, cx: &mut App) -> Option<Rc<dyn Page>> {
    #[cfg(target_family = "wasm")]
    return Some(Rc::new(browser::Frame::new()?));
    #[cfg(target_os = "ios")]
    return Some(Rc::new(phone::Phone::new(window)?));
    #[cfg(not(any(target_family = "wasm", target_os = "ios")))]
    None
}
