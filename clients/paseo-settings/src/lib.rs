//! What a person chose for the app, as Paseo's app keeps it.
//!
//! [`load`] reads the choices and says what has to be written. A change goes through
//! [`Kept::change`]. Whatever Paseo keeps there and this crate does not know is written back as it
//! was.

mod choice;
mod desktop;
mod font;
pub mod host;
mod kept;
mod notifications;
mod number;
pub mod project;
pub mod project_icon;
pub mod providers;
mod settings;
mod sidebar;
pub mod skills;
pub mod terminals;

pub use choice::{
    ChatDisplay, ContentWidth, PullRequestPlace, SendBehavior, SendShortcut, ServiceUrls,
    SyntaxTheme, ThemeChoice, TitleSource, Trailing, Width,
};
pub use desktop::{DESKTOP_SETTINGS, Desktop};
pub use font::{FontFamily, FontSize, SizeOf};
pub use kept::{Kept, Loaded, MIGRATIONS, SETTINGS, SETTINGS_BEFORE, Write, load};
pub use notifications::{Happening, Notifications, Plugins};
pub use number::whole;
pub use settings::{Code, Content, Device, Interface, Scrollback, Settings, SidePane};
pub use sidebar::SidebarFooter;
