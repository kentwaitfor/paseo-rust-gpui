//! The program with the real Chromium, without any window.
//!
//! `node browser/build.mjs --test` runs these. They load pages only from this machine.
#![cfg(target_os = "linux")]

mod input;
mod life;
mod pages;
mod program;
mod safety;
