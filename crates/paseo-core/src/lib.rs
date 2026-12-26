//! The daemon's rules. One module for each domain, and no domain uses another.
//!
//! Nothing here opens a socket, a file or a process, or reads the clock. Callers pass in the time.

pub mod access;
pub mod agents;
pub mod asking;
pub mod copies;
pub mod files;
pub mod git;
pub mod icons;
pub mod names;
pub mod pictures;
pub mod program_updates;
pub mod project_config;
pub mod pull_requests;
pub mod pushes;
pub mod remotes;
pub mod schedules;
pub mod scripts;
pub mod search;
pub mod skills;
pub mod suggestions;
pub mod tickets;
pub mod timeline;
pub mod watches;
pub mod workspaces;
