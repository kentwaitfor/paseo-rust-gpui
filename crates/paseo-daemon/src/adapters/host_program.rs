//! Runs the programs that talk to code hosts. They handle the sign-ins, and their tokens stay with them.

use std::io::ErrorKind;
use std::process::Stdio;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use url::Url;

use crate::adapters::program::Launch;
use crate::adapters::starting::Start;
use crate::code_hosts::{Failure, Opened, Tool};

const LIMIT: Duration = Duration::from_secs(30);

/// A program for one kind of code host.
pub struct HostProgram {
    pub tool: Tool,
    pub launch: Launch,
    pub env: &'static [(&'static str, &'static str)],
    /// Whether a text is about a sign-in that is missing or did not work.
    pub is_about_the_sign_in: fn(&str) -> bool,
    /// Clients never see what comes after these arguments.
    pub secrets: &'static [&'static str],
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

    /// A failure of this program that only its answer shows.
    pub fn refused(&self, args: &[&str], said: &str, printed: &str) -> Failure {
        Failure::Refused {
            tool: self.tool,
            command: self.shown(args),
            said: said.to_owned(),
            printed: printed.to_owned(),
        }
    }

    fn shown(&self, args: &[impl AsRef<str>]) -> String {
        let mut is_secret = false;
        let words = args.iter().map(|arg| {
            let arg = arg.as_ref();
            let shown = if is_secret { "<redacted>" } else { arg };
            is_secret = self.secrets.contains(&arg);
            shown
        });
        words.collect::<Vec<_>>().join(" ")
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

/// What a program printed.
pub struct Printed {
    pub answer: String,
    /// The rest, such as warnings.
    pub said: String,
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

    /// Returns its answer.
    pub async fn run(self) -> Result<String, Failure> {
        self.run_whole().await.map(|printed| printed.answer)
    }

    pub async fn run_whole(self) -> Result<Printed, Failure> {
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
                    command: self.program.shown(&self.args),
                    said,
                    printed,
                },
            }
        };
        let ran = tokio::time::timeout(self.limit, async {
            command.start()?.wait_with_output().await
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
        Ok(Printed {
            answer: text(&ran.stdout),
            said: String::from_utf8_lossy(&ran.stderr).into_owned(),
        })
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

/// The address of a page, if it is one for a browser.
pub fn web_address(text: Option<String>) -> Option<String> {
    let is_web =
        |text: &String| Url::parse(text).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
    text.filter(is_web)
}

/// The address of a pull request in what a program printed. `part` comes before its number.
pub fn opened(printed: &str, part: &str) -> Option<Opened> {
    let starts = printed.match_indices("http").map(|(at, _)| &printed[at..]);
    starts.into_iter().find_map(|text| {
        let word = text.split_whitespace().next()?;
        let rest = word.strip_prefix("https://");
        let rest = rest.or_else(|| word.strip_prefix("http://"))?;
        let scheme = word.len() - rest.len();
        let parts = rest.match_indices(part).filter(|(at, _)| *at > 0);
        parts.into_iter().find_map(|(at, _)| {
            let number = &rest[at + part.len()..];
            let digits = number.bytes().take_while(u8::is_ascii_digit).count();
            Some(Opened {
                number: number[..digits].parse().ok()?,
                url: word[..scheme + at + part.len() + digits].to_owned(),
            })
        })
    })
}

/// Whether a text has one of these in it, and not only as a part of a word. They are in lower case.
pub fn says_any(text: &str, all: &[&str]) -> bool {
    let text = text.to_ascii_lowercase();
    all.iter().any(|words| {
        text.match_indices(words).any(|(at, _)| {
            let in_word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
            let (before, after) = (&text[..at], &text[at + words.len()..]);
            !before.as_bytes().last().is_some_and(in_word)
                && !after.as_bytes().first().is_some_and(in_word)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_of_a_new_merge_request_is_found() {
        let found = |printed: &str| {
            opened(printed, "/merge_requests/").map(|opened| (opened.url, opened.number))
        };
        let new = "Creating https://git.example.com/a\n!7 Work\n https://git.example.com/a/b/-/merge_requests/7?x\n";
        let address = "https://git.example.com/a/b/-/merge_requests/7";
        assert_eq!(found(new), Some((address.into(), 7)));
        let old = "see http://git.example.com/a/merge_requests/12.";
        let address = "http://git.example.com/a/merge_requests/12";
        assert_eq!(found(old), Some((address.into(), 12)));
        assert_eq!(found("https://git.example.com/a/merge_requests/new"), None);
    }
}
