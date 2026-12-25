//! Runs the programs that talk to code hosts. They handle the sign-ins, and their tokens stay with them.

use std::io::ErrorKind;
use std::process::Stdio;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::adapters::program::Launch;
use crate::code_hosts::{Failure, Tool};

const LIMIT: Duration = Duration::from_secs(30);

/// A program for one kind of code host.
pub struct HostProgram {
    pub tool: Tool,
    pub launch: Launch,
    pub env: &'static [(&'static str, &'static str)],
    /// Whether a text is about a sign-in that is missing or did not work.
    pub is_about_the_sign_in: fn(&str) -> bool,
}

impl HostProgram {
    pub fn call(&self, args: &[&str]) -> Call<'_> {
        Call {
            program: self,
            args: args.iter().map(|&arg| arg.to_owned()).collect(),
            folder: None,
            env: vec![],
            limit: LIMIT,
            is_quiet: false,
        }
    }

    /// Reads an answer. Nothing at all means the same as `empty`.
    pub fn read<T: DeserializeOwned>(&self, printed: &str, empty: &str) -> Result<T, Failure> {
        let printed = if printed.is_empty() { empty } else { printed };
        serde_json::from_str(printed).map_err(|error| Failure::Unreadable {
            tool: self.tool,
            why: match error.is_data() {
                true => "unexpected response format",
                false => "invalid JSON",
            },
        })
    }
}

/// One start of a program.
pub struct Call<'a> {
    program: &'a HostProgram,
    args: Vec<String>,
    folder: Option<&'a str>,
    env: Vec<(&'static str, &'a str)>,
    limit: Duration,
    is_quiet: bool,
}

impl<'a> Call<'a> {
    pub fn within(mut self, folder: &'a str) -> Self {
        self.folder = Some(folder);
        self
    }

    pub fn with(mut self, name: &'static str, value: &'a str) -> Self {
        self.env.push((name, value));
        self
    }

    pub fn limit(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }

    /// Only whether it works counts. What it prints is never read, because it can be a token.
    pub fn quietly(mut self) -> Self {
        self.is_quiet = true;
        self
    }

    /// Returns what it printed.
    pub async fn run(self) -> Result<String, Failure> {
        let HostProgram { tool, launch, .. } = self.program;
        if launch.find().is_none() {
            return Err(Failure::NotInstalled(*tool));
        }
        let mut command = launch.command();
        command
            .args(&self.args)
            .envs(self.program.env.iter().copied())
            .envs(self.env)
            .stdin(Stdio::null())
            .stdout(match self.is_quiet {
                true => Stdio::null(),
                false => Stdio::piped(),
            })
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if let Some(folder) = self.folder {
            command.current_dir(folder);
        }
        let refused = |said: String, printed: String| {
            let command = self.args.join(" ");
            // Paseo looks into the command, too, so a title about sign-ins looks like one that is missing.
            let is_signed_out = [&said, &command]
                .into_iter()
                .any(|text| (self.program.is_about_the_sign_in)(text));
            match is_signed_out {
                true => Failure::SignedOut { tool: *tool, said },
                false => Failure::Refused {
                    tool: *tool,
                    command,
                    said,
                    printed,
                },
            }
        };
        let ran = tokio::time::timeout(self.limit, async {
            command.spawn()?.wait_with_output().await
        });
        let ran = match ran.await {
            Err(_) => return Err(refused("it took too long".into(), String::new())),
            Ok(Err(error)) if error.kind() == ErrorKind::NotFound => {
                return Err(Failure::NotInstalled(*tool));
            }
            Ok(Err(error)) => return Err(refused(error.to_string(), String::new())),
            Ok(Ok(ran)) => ran,
        };
        if !ran.status.success() {
            let said = String::from_utf8_lossy(&ran.stderr).into_owned();
            return Err(refused(said, text(&ran.stdout)));
        }
        Ok(text(&ran.stdout))
    }
}

fn text(printed: &[u8]) -> String {
    String::from_utf8_lossy(printed).trim().to_owned()
}

/// Takes a value of a wrong kind for a missing one.
pub fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    from: D,
) -> Result<T, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

/// Takes no `null`, as Paseo does for most values that can be missing.
pub fn not_null<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// Milliseconds since 1970, or 0 if there is no such time.
pub fn moment(text: Option<&str>) -> i64 {
    let at = text.and_then(|text| text.parse::<jiff::Timestamp>().ok());
    at.map_or(0, jiff::Timestamp::as_millisecond)
}
