//! Shows HTML files as pages.
//!
//! Such a file can come from an agent or from a repository of somebody else, so nobody trusts it. Its
//! scripts run, but they get nothing from the network and see nothing of the app: [`Document`] is what
//! makes a file safe, and each system shows it in a [`Page`] of its own. Where there is none,
//! [`HtmlSource`] shows what is in the file.

mod document;
mod navigation;
mod page;
mod source;
mod view;

pub use document::Document;
pub use navigation::{Goes, Guard};
pub use page::Page;
pub use source::HtmlSource;
pub use view::{HtmlPreview, PREVIEW};
