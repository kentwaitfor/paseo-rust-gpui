//! The command center: one field that finds workspaces, actions, files and what was archived.
//!
//! [`View::sections`] decides what is listed for what was typed, [`List`] puts it into lines, and
//! [`Chooser`] knows which row Enter takes. [`Center`] turns between tabs and lists. Nothing here draws or asks a host.

mod center;
mod chooser;
mod entry;
mod list;
mod row;
mod score;
mod sections;
mod tab;
mod workspaces;

pub use center::{Center, Did, Key};
pub use chooser::{Chooser, Expected, Settled};
pub use entry::{Entry, Group, Look, Rank, Shown, Sublist, SublistName, Task, sort};
pub use list::{Direction, Line, List, Metrics};
pub use row::{Agent, App, Archived, ArchivedAgent, Hit, Row, RowId, ShowAll, Workspace};
pub use sections::{ARCHIVED_AGENTS, Page, Section, SectionId, Title, View};
pub use tab::{Move, Tab};
