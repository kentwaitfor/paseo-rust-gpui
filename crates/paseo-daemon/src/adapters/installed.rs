//! What the user can hear about a provider's program: its version, and where it was looked for.
//!
//! The text is for people who look for a fault, so it has the form that Paseo's report has.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use super::program::{Launch, command};
use crate::adapters::starting::Start;

/// How long a program may take to print something short.
const LIMIT: Duration = Duration::from_secs(5);
const SEARCH_LIMIT: Duration = Duration::from_secs(3);
/// A program that runs for so long has started.
const START_LIMIT: Duration = Duration::from_secs(2);
/// The longest output, in bytes.
const MOST: usize = 1024 * 1024;
const MOST_OF_SEARCH: usize = 32 * 1024;
/// The longest text in a report, in characters.
const SHOWN: usize = 4096;

/// What a program printed.
#[derive(Debug, Default)]
pub struct Printed {
    pub stdout: String,
    pub stderr: String,
}

impl Printed {
    /// All of it as one text.
    pub fn joined(&self) -> String {
        let mut parts = vec![self.stdout.trim(), self.stderr.trim()];
        parts.retain(|part| !part.is_empty());
        parts.join("\n")
    }
}

/// Why a program printed nothing useful.
#[derive(Debug)]
pub struct Failure {
    pub message: String,
    code: Option<String>,
    signal: Option<&'static str>,
    printed: Printed,
}

impl Failure {
    /// What the program printed. If it wrote nothing about the failure, the message says it.
    pub fn words(self) -> String {
        let Self {
            message,
            mut printed,
            ..
        } = self;
        if printed.stderr.is_empty() {
            printed.stderr = message;
        }
        printed.joined()
    }

    /// All that is known, for a report.
    pub fn described(&self) -> String {
        let mut lines = vec![self.message.trim().to_owned()];
        let mut add = |name: &str, value: &str| {
            if !value.trim().is_empty() {
                lines.push(format!("{name}: {}", shortened(value)));
            }
        };
        add("exit code", self.code.as_deref().unwrap_or_default());
        add("signal", self.signal.unwrap_or_default());
        add("stderr", &self.printed.stderr);
        add("stdout", &self.printed.stdout);
        lines.join("\n")
    }
}

/// Runs a program that ends by itself soon. `shown` is how to name the command.
async fn run(
    mut command: Command,
    shown: &str,
    limit: Duration,
    most: usize,
) -> Result<Printed, Failure> {
    let failure = |message: String, code: Option<String>, signal, printed| Failure {
        message,
        code,
        signal,
        printed,
    };
    let broken = |error: std::io::Error| failure(error.to_string(), None, None, Printed::default());
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.start().map_err(|error| {
        let code = match error.kind() {
            std::io::ErrorKind::NotFound => "ENOENT",
            std::io::ErrorKind::PermissionDenied => "EACCES",
            _ => return broken(error),
        };
        let program = shown.split(' ').next().unwrap_or_default();
        let message = format!("spawn {program} {code}");
        failure(message, Some(code.into()), None, Printed::default())
    })?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let ended = async {
        let (stdout, stderr) = tokio::join!(read(stdout, most), read(stderr, most));
        let printed = Printed {
            stdout: stdout?,
            stderr: stderr?,
        };
        Ok::<_, std::io::Error>((child.wait().await?, printed))
    };
    let failed = |stderr: &str| format!("Command failed: {shown}\n{stderr}");
    match tokio::time::timeout(limit, ended).await {
        Err(_) => Err(failure(
            failed(""),
            None,
            Some("SIGTERM"),
            Printed::default(),
        )),
        Ok(Err(error)) => Err(broken(error)),
        Ok(Ok((status, printed))) if status.success() => Ok(printed),
        Ok(Ok((status, printed))) => {
            let code = status.code().map(|code| code.to_string());
            Err(failure(failed(&printed.stderr), code, None, printed))
        }
    }
}

async fn read(from: Option<impl AsyncRead + Unpin>, most: usize) -> std::io::Result<String> {
    let mut bytes = vec![];
    if let Some(from) = from {
        let most = u64::try_from(most).unwrap_or(u64::MAX);
        from.take(most).read_to_end(&mut bytes).await?;
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// What the program prints with these arguments, in the environment that it has for an agent.
pub async fn ask(launch: &Launch, arguments: &[&str]) -> Result<Printed, Failure> {
    let program = launch.path();
    let words = launch.arguments.iter().map(String::as_str);
    let words: Vec<&str> = words.chain(arguments.iter().copied()).collect();
    let shown = [&[&*program], &words[..]].concat().join(" ");
    let mut command = launch.command();
    command.args(arguments);
    run(command, &shown, LIMIT, MOST).await
}

/// Whether the program starts. A whole path only has to lead to something. Of a name, every program
/// that a shell could find has a try.
pub async fn is_there(launch: &Launch) -> bool {
    if launch.program.contains('/') {
        let path = Path::new(&launch.program);
        // Paseo also runs it first, which clients wait for.
        return starts(path).await || path.is_absolute() && path.exists();
    }
    let found: Vec<_> = launch.find_all().collect();
    for program in found {
        if starts(&program).await {
            return true;
        }
    }
    false
}

/// Whatever the program answers, it runs. It does not if the system ends it.
async fn starts(program: &Path) -> bool {
    let mut command = command(program);
    command
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let Ok(mut child) = command.start() else {
        return false;
    };
    match tokio::time::timeout(START_LIMIT, child.wait()).await {
        Ok(ended) => ended.is_ok_and(|status| status.code().is_some()),
        Err(_) => true,
    }
}

/// What the program prints as its version. Some put it on the wrong stream or give it colors.
pub async fn version(launch: &Launch) -> Result<String, Failure> {
    let printed = ask(launch, &["--version"]).await?;
    let plain = |text: &str| without_colors(text).trim().to_owned();
    let stdout = plain(&printed.stdout);
    Ok(if stdout.is_empty() {
        plain(&printed.stderr)
    } else {
        stdout
    })
}

/// A text of rows below a title.
pub struct Report(String);

impl Report {
    pub fn new(title: &str) -> Self {
        Self(title.into())
    }

    pub fn row(&mut self, name: &str, value: &str) {
        self.line(&format!("{name}: {value}"));
    }

    pub fn line(&mut self, line: &str) {
        self.0.push_str("\n  ");
        self.0.push_str(line);
    }

    pub fn text(self) -> String {
        self.0
    }

    /// Where the daemon and the user's shell look for a program. `name` is what they look for. It
    /// is `None` if the user gave a whole path.
    pub async fn search(&mut self, launch: &Launch, name: Option<&str>) {
        let path = std::env::var("PATH").unwrap_or_default();
        let path = launch.environment.get("PATH").unwrap_or(&path);
        self.row("Command source", launch.source());
        let configured = [std::slice::from_ref(&launch.program), &launch.arguments].concat();
        self.row("Configured command", &configured.join(" "));
        self.row("Daemon PATH", or(&shortened(path), "(empty)"));
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        self.row("Daemon shell", &shell);
        let Some(name) = name else {
            self.row("PATH matches", "not checked");
            return;
        };
        let named = Launch::new(name, None, Default::default());
        let matches = named.find_all();
        let matches: Vec<_> = matches.map(|found| found.display().to_string()).collect();
        self.row("PATH matches", or(&matches.join("\n    "), "none"));
        let mut which = command("/usr/bin/which");
        which.args(["-a", name]);
        let found = search(which, &format!("/usr/bin/which -a {name}")).await;
        self.row(&format!("which -a {name}"), &found);
        let question = format!("type -a '{name}'");
        let mut kind = command(&shell);
        kind.args(["-lc", &question]);
        let found = search(kind, &format!("{shell} -lc {question}")).await;
        let shell = shell.rsplit('/').next().unwrap_or_default();
        self.row(&format!("{shell} -lc type -a {name}"), &found);
    }

    pub fn place(&mut self, launch: &Launch) {
        let found = launch.find().map(|path| path.display().to_string());
        self.row("Resolved path", found.as_deref().unwrap_or("not found"));
    }

    /// What the program prints as its version, if it is there.
    pub async fn version(&mut self, launch: &Launch) {
        let version = match launch.find() {
            Some(_) => match version(launch).await {
                Ok(version) => or(&version, "unknown").to_owned(),
                Err(failure) => format!("error: {}", failure.described()),
            },
            None => "unknown".into(),
        };
        self.row("Version", &version);
    }
}

fn or<'a>(text: &'a str, none: &'a str) -> &'a str {
    if text.is_empty() { none } else { text }
}

/// A report about a program. `usual` is the name that it has when the user chose no other one.
pub async fn report(title: &str, usual: &str, launch: &Launch) -> String {
    let mut report = Report::new(title);
    report.search(launch, Some(usual)).await;
    let binary = match launch.is_chosen {
        true => "Binary (override)",
        false => "Binary",
    };
    report.row(binary, &launch.program);
    report.place(launch);
    report.version(&launch.without_environment()).await;
    report.text()
}

/// What a command found out about where a program is.
async fn search(command: Command, shown: &str) -> String {
    match run(command, shown, SEARCH_LIMIT, MOST_OF_SEARCH).await {
        Ok(Printed { stdout, stderr }) => {
            let mut parts = vec![shortened(&stdout)];
            let stderr = shortened(&stderr);
            if !stderr.is_empty() {
                parts.push(format!("stderr: {stderr}"));
            }
            parts.retain(|part| !part.is_empty());
            if parts.is_empty() {
                "(no output)".into()
            } else {
                parts.join("\n")
            }
        }
        Err(failure) => failure.described(),
    }
}

/// The beginning of a text that is too long for a report.
pub fn shortened(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…(truncated)", &text[..end]),
        None => text.into(),
    }
}

/// Without the codes that color a terminal.
fn without_colors(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut parts = text.split("\u{1b}[");
    plain.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let end = part.find(|c: char| ('@'..='~').contains(&c));
        plain.push_str(end.map_or("", |end| &part[end + 1..]));
    }
    plain
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::adapters::files::TestFolder;

    fn script(folder: &TestFolder, text: &str) -> Launch {
        let path = folder.0.join("tool");
        std::fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let command = vec![path.display().to_string(), "own".into()];
        let environment = [("SECRET".to_owned(), "hidden".to_owned())].into();
        Launch::new("tool", Some(command), environment)
    }

    #[tokio::test]
    async fn a_version_can_be_colored_or_on_the_wrong_stream() {
        let folder = TestFolder::new();
        let launch = script(&folder, "printf '\\033[1mtool %s %s\\033[0m\\n' $1 $2 >&2");
        assert_eq!(version(&launch).await.unwrap(), "tool own --version");
    }

    #[tokio::test]
    async fn a_report_says_why_a_program_fails_but_not_its_environment() {
        let folder = TestFolder::new();
        let launch = script(&folder, "echo out; echo \"no $SECRET\" >&2; exit 3");
        let path = launch.path();
        let report = report("Tool", "tool-that-nobody-has", &launch).await;
        let has = |part: &str| assert!(report.contains(part), "{part} is not in {report}");
        assert!(report.starts_with("Tool\n  Command source: override\n"));
        has(&format!("  Configured command: {path} own\n"));
        has("  PATH matches: none\n");
        has(&format!(
            "  Binary (override): {path}\n  Resolved path: {path}\n  Version: error: \
             Command failed: {path} own --version\nno\nexit code: 3\nstderr: no\nstdout: out"
        ));
        assert!(!report.contains("hidden"));
    }

    #[tokio::test]
    async fn a_program_is_there_if_it_starts() {
        let folder = TestFolder::new();
        let named =
            |text: &str| Launch::new(&script(&folder, text).path(), None, Default::default());
        assert!(is_there(&named("exit 3")).await);
        assert!(starts(Path::new(&named("exit 3").path())).await);
        assert!(!starts(Path::new(&named("kill -9 $$").path())).await);
        // Paseo takes a whole path at its word.
        assert!(is_there(&named("kill -9 $$")).await);
        let missing = folder.0.join("nothing").display().to_string();
        assert!(!is_there(&Launch::new(&missing, None, Default::default())).await);
        assert!(
            !is_there(&Launch::new(
                "tool-that-nobody-has",
                None,
                Default::default()
            ))
            .await
        );
    }

    #[tokio::test]
    async fn a_missing_program_is_no_failure() {
        let missing = Launch::new("tool-that-nobody-has", None, Default::default());
        let report = report("Tool", "tool-that-nobody-has", &missing).await;
        assert!(report.ends_with(
            "  Binary: tool-that-nobody-has\n  Resolved path: not found\n  Version: unknown"
        ));
    }
}
