//! The daemon that the desktop app starts for its own data folder. Other programs can use the same
//! folder, so the app only ever stops the daemon that it started itself, or the one that the user
//! was shown and confirmed.

#[cfg(unix)]
mod computer;
#[cfg(unix)]
mod environment;
#[cfg(unix)]
mod home;
mod lock;
mod machine;
mod own;
mod start;

#[cfg(unix)]
pub use computer::Computer;
#[cfg(unix)]
pub use environment::environment;
#[cfg(unix)]
pub use home::{Home, NoHome};
pub use lock::{Instance, Lock, Pid};
pub use machine::{Launcher, Machine, Unreadable};
pub use own::{NotStopped, OwnDaemon, Stopped, running};
pub use start::{Address, NotStarted, Ready};
