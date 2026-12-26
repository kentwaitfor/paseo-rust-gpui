use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Switches that something around the app may add at any place. They say nothing about a project.
/// Paseo's list.
const AROUND: [&str; 3] = [
    "--allow-file-access-from-files",
    "--disable-gpu",
    "--no-sandbox",
];
const AROUND_WITH_VALUE: [&str; 7] = [
    "-psn_",
    "--class=",
    "--force-device-scale-factor=",
    "--inspect=",
    "--ozone-platform=",
    "--remote-debugging-address=",
    "--remote-debugging-port=",
];

/// What the app was started with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launch {
    folder: Option<PathBuf>,
}

impl Launch {
    /// Reads the arguments without the program itself. A folder counts only at the end, after
    /// nothing but switches.
    pub fn read(arguments: impl IntoIterator<Item = OsString>) -> Self {
        let mut is_over = false;
        let mut arguments: Vec<_> = arguments.into_iter().collect();
        arguments.retain(|argument| {
            is_over |= argument == "--";
            is_over || !is_around(argument)
        });
        let last = arguments.pop();
        let is_switch = |argument: &OsString| argument.as_encoded_bytes().starts_with(b"-");
        let last = last.filter(|_| arguments.iter().all(is_switch));
        Self::with_folder(last.map(PathBuf::from))
    }

    /// Takes the folder only if it is there.
    pub(crate) fn with_folder(folder: Option<PathBuf>) -> Self {
        Self {
            folder: folder.filter(|folder| folder.is_absolute() && folder.is_dir()),
        }
    }

    /// The project to open in the new window.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }
}

fn is_around(argument: &OsString) -> bool {
    let argument = argument.as_encoded_bytes();
    AROUND.iter().any(|one| argument == one.as_bytes())
        || AROUND_WITH_VALUE
            .iter()
            .any(|one| argument.starts_with(one.as_bytes()))
}
