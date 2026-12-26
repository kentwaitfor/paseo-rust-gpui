//! Draws how a person adds a daemon.
//!
//! [`Ways`] lists the ways to do it. [`AddHost`], [`AddRemoteSsh`] and [`PairLink`] are their forms. `paseo-hosts`
//! decides what the typed texts mean. The forms draw them, and say with [`Connect`] what the user
//! wants to reach. They do not know how to connect.

mod add_host;
mod fields;
pub mod names;
mod pair_link;
mod refusal;
mod refused_host;
mod remote_ssh;
mod trust;
mod ways;

use gpui::{Context, EventEmitter, SharedString, Window};
use paseo_hosts::{Refusal, Target};
use paseo_ui::names::Name;
use paseo_ui::sheet::Filling;

pub use add_host::AddHost;
pub use pair_link::PairLink;
pub use refused_host::{RefusedHost, Reply};
pub use remote_ssh::AddRemoteSsh;
pub use trust::{Trust, Trusted};
pub use ways::{Way, Ways};

/// The user wants to reach this. The form waits until it is told how that went.
pub struct Connect(pub Target);

/// The user wants to add a daemon in another way. The form is done.
pub struct Back;

/// A form that asks for a connection.
pub trait Connecting: Filling + EventEmitter<Connect> + EventEmitter<Back> {
    /// Of its sheet.
    const NAME: Name;

    /// It is done. The sheet goes away.
    fn succeed(&mut self, cx: &mut Context<Self>);
    /// The user went back on it, and can try again.
    fn cancel(&mut self, cx: &mut Context<Self>);
    /// Says what went wrong, and lets the user try again.
    fn fail(&mut self, what: impl Into<SharedString>, cx: &mut Context<Self>);
    /// The daemon is there, and does not take the app in.
    fn refuse(&mut self, refusal: Refusal, window: &mut Window, cx: &mut Context<Self>);
}
