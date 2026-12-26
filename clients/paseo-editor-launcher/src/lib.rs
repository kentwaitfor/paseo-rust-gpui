//! The device of [`paseo_editors`], for macOS and Linux.
//!
//! [`Device`] looks for programs, and [`start`] starts one. What is to open with the program of the
//! system, or to show in its folder, is for GPUI. All of it waits for the disk or the system, so it
//! belongs on a thread in the background.
#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::collections::BTreeMap;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use paseo_editors::{
    Disk, Entry, EntryKind, Launch, Machine, Offer, Refusal, Request, System, launch, offered,
    open_by_default,
};

/// The device that the app runs on.
#[derive(Debug, Clone)]
pub struct Device {
    environment: BTreeMap<String, String>,
    home: String,
}

impl Device {
    /// With the variables of this process.
    pub fn new() -> Self {
        let variables = std::env::vars_os();
        let variables = variables.map(|(name, value)| {
            let text = |text: std::ffi::OsString| text.to_string_lossy().into_owned();
            (text(name), text(value))
        });
        Self::with(variables.collect())
    }

    /// With other variables, such as those that the person's shell sets.
    pub fn with(environment: BTreeMap<String, String>) -> Self {
        let home = environment.get("HOME").cloned();
        let home = home.or_else(|| Some(std::env::home_dir()?.to_string_lossy().into_owned()));
        Self {
            environment,
            home: home.unwrap_or_default(),
        }
    }

    fn machine(&self) -> Machine<'_> {
        Machine {
            system: if cfg!(target_os = "macos") {
                System::MacOs
            } else {
                System::Linux
            },
            environment: &self.environment,
            home: &self.home,
            disk: &RealDisk,
        }
    }

    /// The programs that are here, see [`offered`].
    pub fn offered(&self, workspace: Option<&str>) -> io::Result<Vec<Offer>> {
        offered(&self.machine(), workspace)
    }

    /// How to open it in this program, see [`launch`].
    pub fn launch(&self, program: &str, request: &Request) -> Result<Launch, Refusal> {
        launch(program, request, &self.machine())
    }

    /// How to open it with the program of the system, see [`open_by_default`].
    pub fn open_by_default(&self, path: &str) -> Result<Launch, Refusal> {
        open_by_default(path, &self.machine())
    }
}

impl Default for Device {
    fn default() -> Self {
        Self::new()
    }
}

struct RealDisk;

impl Disk for RealDisk {
    fn exists(&self, path: &str) -> bool {
        Path::new(path).exists()
    }

    fn list(&self, folder: &str) -> io::Result<Vec<Entry>> {
        let entry = |entry: io::Result<std::fs::DirEntry>| {
            let entry = entry?;
            let kind = entry.file_type()?;
            Ok(Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                kind: if kind.is_file() {
                    EntryKind::File
                } else if kind.is_dir() {
                    EntryKind::Folder
                } else {
                    EntryKind::Other
                },
            })
        };
        std::fs::read_dir(folder)?.map(entry).collect()
    }
}

/// Starts a program as [`Launch::Start`] tells it, and returns when it runs. It stays when the app ends.
pub fn start(
    command: &str,
    arguments: &[String],
    environment: &BTreeMap<String, String>,
) -> io::Result<()> {
    let mut program = Command::new(command)
        .args(arguments)
        .env_clear()
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // So Ctrl+C in the terminal of the app does not end it.
        .process_group(0)
        .spawn()?;
    // The system keeps a program that ended until somebody asks for it.
    let asks = thread::Builder::new().name("editor".into());
    let _ = asks.spawn(move || program.wait());
    Ok(())
}
