//! What changed in a workspace.
//!
//! [`Changes`] asks the daemon about the workspaces that somebody looks at, and turns what it sends
//! into files. [`Tree`] sorts these files into folders. [`OpenCommit`] gathers what one commit changed.

mod changes;
mod checkout;
mod commit;
mod commits;
mod comparison;
mod frames;
mod older;
mod revision;
mod tree;

pub use changes::{Changes, Diff, Problem, WatchId, Wish};
pub use checkout::{Checkout, Git};
pub use commit::{CommitDiff, CommitFile, CommitFiles, OpenCommit};
pub use commits::{Commit, Commits};
pub use comparison::Comparison;
pub use older::file;
pub use revision::{Broken, Revisions, Told};
pub use tree::{Row, Tree};
