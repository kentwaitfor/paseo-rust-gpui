//! What draws the page.

use std::rc::Rc;

use paseo_ui::system_view::SystemView;

use crate::document::Document;

#[cfg(target_family = "wasm")]
mod browser;

/// The part of a system that draws web pages. It goes away when it is dropped.
pub trait Page: SystemView {
    /// Starts anew with a document.
    fn load(&self, document: &Document);
}

/// `None` if there is none here.
pub(crate) fn of_this_system() -> Option<Rc<dyn Page>> {
    #[cfg(target_family = "wasm")]
    return Some(Rc::new(browser::Frame::new()?));
    #[cfg(not(target_family = "wasm"))]
    None
}
