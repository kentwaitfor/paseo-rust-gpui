//! OpenCode. The daemon starts the user's own `opencode` program as a web server that only this
//! machine can reach. The program keeps the sign-ins and the conversations, and this module never
//! reads the sign-ins.

mod catalog;
mod details;
mod history;
mod http;
mod images;
mod metrics;
mod options;
mod prompt;
mod requests;
mod timeline;
mod wire;

pub const ID: &str = "opencode";
