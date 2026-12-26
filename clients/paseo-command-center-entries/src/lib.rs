//! The actions and choices that Paseo has in its command center.
//!
//! Each part of the app says how things are with it, and gets its entries: [`root`] always,
//! [`workspace`] while one is open, and [`agent`] and [`rewind`] beside a message box. Choosing one says
//! with [`Do`] what to do. Nothing here does it.

mod agent;
mod build;
mod does;
mod rewind;
mod root;
mod workspace;

pub use agent::agent;
pub use does::{Do, Panel, Place, TabDo};
pub use rewind::rewind;
pub use root::{Root, root};
pub use workspace::{OpenTab, TabKind, Workspace, workspace};

use paseo_command_center::App;
use paseo_command_center_view::{Glyph, Looks};
use paseo_shortcuts::Action;
use paseo_workspaces::WorkspaceKey;

/// The app whose command center this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paseo;

impl App for Paseo {
    type Key = WorkspaceKey;
    type Action = Do;
    type Icon = Glyph;
}

impl Looks for Paseo {
    fn shortcut(action: &Do) -> Option<Action> {
        action.shortcut()
    }
}
