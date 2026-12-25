use std::io::ErrorKind;
use std::process::Stdio;
use std::time::Duration;

use serde::de::DeserializeOwned;

use crate::adapters::program::Launch;

const LIMIT: Duration = Duration::from_secs(30);

/// Why `gh` had no answer. The texts are Paseo's, because clients show them.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Failure {
    #[error("GitHub CLI (gh) is not installed or not in PATH")]
    NotInstalled,
    #[error("GitHub CLI authentication failed")]
    SignedOut {
        /// What `gh` wrote about it.
        said: String,
    },
    #[error("GitHub CLI command failed: gh {command}")]
    Refused {
        command: String,
        /// What it wrote about the failure.
        said: String,
        /// What it printed in spite of it, such as the answers to other parts of the question.
        printed: String,
    },
    #[error("Could not read gh response: {0}")]
    Unreadable(&'static str),
    #[error("Unable to resolve GitHub repository for pull request creation")]
    NoRepository,
    #[error("Unable to resolve GitHub repository for pull request checkout")]
    NoRepositoryToCheckOut,
    #[error("Pull request not found")]
    NoPullRequest,
    #[error("GitHub repository is missing owner identity: {0}")]
    NoOwner(String),
    #[error("Unable to verify GitHub Enterprise host {0}")]
    HostUnclear(String),
    /// The regular looks leave the rest of what GitHub allows to the user.
    #[error("GitHub GraphQL polling paused until {0}")]
    Paused(jiff::Timestamp),
}

impl Failure {
    /// What `gh` wrote about it, or else our own words.
    pub fn explanation(&self) -> String {
        match self {
            Self::SignedOut { said } | Self::Refused { said, .. } if !said.is_empty() => {
                said.clone()
            }
            other => other.to_string(),
        }
    }

    /// Whether `gh` was asked, but there is no such thing or it may not be seen.
    pub fn is_about_the_question(&self) -> bool {
        matches!(self, Self::Refused { .. } | Self::Unreadable(_))
    }

    pub fn is_about_the_limit(&self) -> bool {
        let Self::Refused { said, .. } = self else {
            return false;
        };
        let said = said.to_lowercase();
        let is_named = said.contains("rate limit") || said.contains("rate_limit");
        is_named && (said.contains("exceed") || said.contains("exhaust"))
    }

    pub fn says(&self, words: &str) -> bool {
        matches!(self, Self::Refused { said, .. } if said.to_lowercase().contains(words))
    }
}

/// One start of `gh`.
pub struct Call<'a> {
    program: &'a Launch,
    args: Vec<String>,
    folder: Option<&'a str>,
    host: Option<&'a str>,
    limit: Duration,
    is_quiet: bool,
    has_questions: bool,
}

impl<'a> Call<'a> {
    pub fn new(program: &'a Launch, args: &[&str]) -> Self {
        Self {
            program,
            args: args.iter().map(|&arg| arg.to_owned()).collect(),
            folder: None,
            host: None,
            limit: LIMIT,
            is_quiet: false,
            has_questions: true,
        }
    }

    pub fn within(mut self, folder: &'a str) -> Self {
        self.folder = Some(folder);
        self
    }

    pub fn on(mut self, host: Option<&'a str>) -> Self {
        self.host = host;
        self
    }

    /// `gh` fails if it wants to know something, and does not try to ask.
    pub fn without_questions(mut self) -> Self {
        self.has_questions = false;
        self
    }

    /// Only whether it works counts. What it prints is never read, because it can be a token.
    pub fn quietly(mut self, limit: Duration) -> Self {
        self.is_quiet = true;
        self.limit = limit;
        self.without_questions()
    }

    /// Returns what it printed.
    pub async fn run(self) -> Result<String, Failure> {
        if self.program.find().is_none() {
            return Err(Failure::NotInstalled);
        }
        let mut command = self.program.command();
        command
            .args(&self.args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(match self.is_quiet {
                true => Stdio::null(),
                false => Stdio::piped(),
            })
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        if !self.has_questions {
            command.env("GH_PROMPT_DISABLED", "1");
        }
        if let Some(folder) = self.folder {
            command.current_dir(folder);
        }
        if let Some(host) = self.host {
            command.env("GH_HOST", host);
        }
        let refused = |said: String, printed: String| match is_about_the_sign_in(&said) {
            true => Failure::SignedOut { said },
            false => Failure::Refused {
                command: self.args.join(" "),
                said,
                printed,
            },
        };
        let ran = tokio::time::timeout(self.limit, async {
            command.spawn()?.wait_with_output().await
        });
        let ran = match ran.await {
            Err(_) => return Err(refused("it took too long".into(), String::new())),
            Ok(Err(error)) if error.kind() == ErrorKind::NotFound => {
                return Err(Failure::NotInstalled);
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

/// Reads an answer. Nothing at all means the same as `empty`.
pub fn read<T: DeserializeOwned>(printed: &str, empty: &str) -> Result<T, Failure> {
    let printed = if printed.is_empty() { empty } else { printed };
    serde_json::from_str(printed).map_err(|error| {
        Failure::Unreadable(match error.is_data() {
            true => "unexpected response format",
            false => "invalid JSON",
        })
    })
}

fn is_about_the_sign_in(said: &str) -> bool {
    let said = said.to_lowercase();
    [
        "gh auth login",
        "not logged into any github hosts",
        "authentication failed",
        "authentication required",
        "bad credentials",
        "http 401",
    ]
    .iter()
    .any(|words| said.contains(words))
}
