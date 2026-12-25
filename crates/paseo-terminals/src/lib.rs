//! Programs in terminals, as Paseo's daemon runs them: started with Paseo's environment, watched by
//! a screen that every client can be brought up to date from, and ended.

mod activity;
mod command;
mod decoder;
mod environment;
mod exit;
mod host;
mod pty;
mod starter;
mod terminal;
mod title;
mod wire;
mod zsh;

pub use activity::{Activity, Attention, Reported, Working};
pub use environment::{Environment, Start};
pub use exit::Exit;
pub use host::{CannotStart, Host, Listed, News, Request, Started};
pub use starter::{Starter, become_program};
pub use terminal::{Cut, Id, Lines, Opened, Revision};
pub use wire::{PaletteForm, SizeForm};
