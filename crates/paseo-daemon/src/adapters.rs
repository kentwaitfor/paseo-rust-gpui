//! What the daemon needs from the machine it runs on.

pub mod acp;
pub mod agent_hooks;
pub mod antigravity;
pub mod catalog_file;
mod child;
pub mod claude;
pub mod codex;
pub mod configured;
pub mod equipped;
pub mod files;
pub mod folder;
pub mod git;
pub mod gitea;
pub mod github;
pub mod gitlab;
pub mod host_program;
mod https;
pub mod icons;
pub mod identity;
mod installed;
mod kept;
pub mod leftovers;
pub mod listening;
pub mod lock_file;
pub mod log_file;
pub mod log_lines;
pub mod machine;
pub mod mock;
pub mod omp;
pub mod opencode;
pub mod owner_socket;
mod patience;
pub mod phones;
pub mod program;
pub mod project_command;
pub mod project_files;
pub mod registry;
pub mod relay_socket;
mod releases;
mod response;
pub mod service_ports;
mod shapes;
pub mod shell;
mod shrink;
pub mod skills;
pub mod ssh;
pub mod starting;
pub mod storage;
pub mod suggest;
mod updater;
pub mod uploads;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "following Git and files needs it next")
)]
pub mod watching;
