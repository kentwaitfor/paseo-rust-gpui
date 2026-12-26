//! The daemon that the desktop app starts for its own data folder. Other programs can use the same
//! folder, so the app only ever stops the daemon that it started itself, or the one that the user
//! was shown and confirmed.

mod lock;
mod machine;
mod own;

pub use lock::{Instance, Lock, Pid};
pub use machine::{Machine, Unreadable};
pub use own::{NotStopped, OwnDaemon, Stopped, running};
