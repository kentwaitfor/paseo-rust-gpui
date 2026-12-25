//! The daemon that the desktop app starts for its own data folder. Other programs can use the same
//! folder, so the app only ever stops the daemon that it started itself, or the one that the user
//! was shown and confirmed.

mod computer;
mod environment;
mod home;
mod lock;
mod machine;
mod own;
mod start;

pub use computer::Computer;
pub use environment::environment;
pub use home::{Home, NoHome};
pub use lock::{Instance, Lock, Pid};
pub use machine::{Launcher, Machine, Unreadable};
pub use own::{NotStopped, OwnDaemon, Stopped, running};
pub use start::{Address, NotStarted, Ready};
