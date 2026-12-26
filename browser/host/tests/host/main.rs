//! The program with the real Chromium, without any window.
//!
//! `node browser/build.mjs --test` runs these. They load pages only from this machine.
#![cfg(any(target_os = "linux", target_os = "macos"))]

#[cfg(target_os = "linux")]
mod capture;
mod clipboard;
mod input;
mod life;
mod pages;
mod permissions;
mod picking;
mod program;
mod safety;
mod window;
