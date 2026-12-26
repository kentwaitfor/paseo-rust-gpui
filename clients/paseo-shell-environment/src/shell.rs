//! How each kind of shell runs a command.

use std::path::{Path, PathBuf};

/// A program that prints its variables: see [`print_if_asked`](crate::print_if_asked).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Printer {
    pub program: PathBuf,
    /// Before the mark. They need no quotes.
    pub arguments: Vec<String>,
}

pub(crate) struct Invocation {
    pub(crate) name: Option<String>,
    pub(crate) arguments: Vec<String>,
}

/// First as a person uses the shell, which reads all of its startup files. Some of them need a
/// terminal, so the second attempt goes without that.
pub(crate) fn attempts(shell: &str, printer: &Printer, mark: &str) -> Vec<Invocation> {
    let kind = Path::new(shell).file_name().unwrap_or_default();
    let kind = kind.to_string_lossy();
    let program = printer.program.to_string_lossy();
    let arguments = printer.arguments.join(" ");
    let print = format!("'{program}' {arguments} '{mark}'");
    let with = |name: Option<String>, flags: &[&str], command: &str| {
        let arguments = flags.iter().chain([&command]);
        Invocation {
            name,
            arguments: arguments.map(|&one| one.to_owned()).collect(),
        }
    };
    let twice = |command: &str| {
        vec![
            with(None, &["-i", "-l", "-c"], command),
            with(None, &["-l", "-c"], command),
        ]
    };
    match &*kind {
        "pwsh" | "powershell" | "pwsh-preview" | "powershell-preview" => {
            vec![with(None, &["-Login", "-Command"], &format!("& {print}"))]
        }
        "nu" => twice(&format!("^{print}")),
        // It puts spaces next to the marks, so nobody finds them. Paseo has the same fault.
        "xonsh" => twice(&format!(
            "import os, json; print(\"{mark}\", json.dumps(dict(os.environ)), \"{mark}\")"
        )),
        "tcsh" | "csh" => vec![
            with(None, &["-ic"], &print),
            // It has no flag for a login that goes with a command, but knows one by the name.
            with(Some(format!("-{kind}")), &["-c"], &print),
        ],
        _ => twice(&print),
    }
}
