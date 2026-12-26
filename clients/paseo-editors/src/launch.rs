//! How to open something in one of the programs.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::{fmt, io};

use paseo_shell_environment::for_others;

use crate::machine::Machine;
use crate::path::{expand_home, trim};
use crate::programs::{PROGRAMS, Way};
use crate::xcode;

/// What to open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The folder of the workspace, or one in it.
    pub workspace: String,
    /// All of its path.
    pub file: Option<String>,
    pub line: Option<NonZeroU32>,
    pub column: Option<NonZeroU32>,
}

/// What the app has to do. If that fails, it shows the reason in a toast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// Start this program without a shell, detached from the app and without its input and output.
    Start {
        command: String,
        arguments: Vec<String>,
        /// All of its variables.
        environment: BTreeMap<String, String>,
    },
    /// Open it with the program that the system has for it.
    Open(String),
    /// Show it in its folder.
    Reveal(String),
}

#[derive(Debug)]
pub enum Refusal {
    Unknown(String),
    NotAbsolute(&'static str),
    Missing(String),
    /// The program was there before, or never.
    Unavailable(&'static str),
    NothingForXcode(String),
    Unreadable(io::Error),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "Unknown editor target: {id}"),
            Self::NotAbsolute(what) => write!(f, "{what} must be an absolute local path"),
            Self::Missing(path) => write!(f, "Path does not exist: {path}"),
            Self::Unavailable(label) => write!(f, "Editor target unavailable: {label}"),
            Self::NothingForXcode(folder) => write!(
                f,
                "No Xcode project, workspace, or Swift package in {folder}"
            ),
            Self::Unreadable(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Refusal {}

/// `program` is the ID of an [`Offer`](crate::Offer).
pub fn launch(program: &str, request: &Request, machine: &Machine<'_>) -> Result<Launch, Refusal> {
    let file = request.file.as_ref();
    let request = Request {
        workspace: find(&request.workspace, "Editor target workspace path", machine)?,
        file: file
            .map(|file| find(file, "Editor target file path", machine))
            .transpose()?,
        ..*request
    };
    let id = trim(program);
    let program = PROGRAMS.iter().find(|program| program.offer.id == id);
    let program = program.ok_or_else(|| Refusal::Unknown(id.into()))?;
    let unavailable = Refusal::Unavailable(program.offer.label);
    let start = |command: String, arguments| Launch::Start {
        command,
        arguments,
        environment: for_others(machine.environment, machine.system),
    };
    let open_app = |app: String, document: String, file: Option<String>| {
        let arguments = ["-a".into(), app, document].into_iter().chain(file);
        start("/usr/bin/open".into(), arguments.collect())
    };
    match program.way {
        Way::Command { app, grammar, .. } => {
            if let Some(command) = machine.find_command(&program.way.commands(machine)) {
                return Ok(start(command, grammar.arguments(&request)));
            }
            // The system finds it by its name.
            let app = app.filter(|app| machine.find_app(app).is_some());
            let app = app.ok_or(unavailable)?;
            Ok(open_app(app.into(), request.workspace, request.file))
        }
        Way::Xcode => {
            let app = machine.find_app(xcode::APP).ok_or(unavailable)?;
            let document = xcode::find_document(&request.workspace, machine);
            let document = document.map_err(Refusal::Unreadable)?;
            let document = document.ok_or(Refusal::NothingForXcode(request.workspace))?;
            Ok(open_app(app, document, request.file))
        }
        Way::FileManager(system) if system == machine.system => Ok(match request.file {
            Some(file) => Launch::Reveal(file),
            None => Launch::Open(request.workspace),
        }),
        Way::FileManager(_) => Err(unavailable),
    }
}

/// Opens a file with the program that the system has for it.
pub fn open_by_default(path: &str, machine: &Machine<'_>) -> Result<Launch, Refusal> {
    find(path, "Default app path", machine).map(Launch::Open)
}

fn find(path: &str, what: &'static str, machine: &Machine<'_>) -> Result<String, Refusal> {
    let path = expand_home(trim(path), machine.home);
    if !path.starts_with('/') {
        return Err(Refusal::NotAbsolute(what));
    }
    if !machine.disk.exists(&path) {
        return Err(Refusal::Missing(path));
    }
    Ok(path)
}
