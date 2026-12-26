//! What a user can read about an agent that does not work. The agent is started for it, and asked for
//! a conversation that nobody uses.

use std::fmt::Display;
use std::future::Future;
use std::time::Duration;

use serde_json::{Map, Value};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::Instant;

use super::offer::Offer;
use super::server::{Errors, Incoming, Server};
use super::{Acp, abilities, leave, opened};
use crate::adapters::installed::{Report, shortened};
use crate::adapters::program::Launch;
use crate::providers::ProviderError;

/// How long each step may take.
const STEP_LIMIT: Duration = Duration::from_secs(20);
/// How long to wait for what an ended program wrote.
const WORDS_LIMIT: Duration = Duration::from_secs(2);
/// Programs that start another one, which comes with a package.
const RUNNERS: [&str; 4] = ["npx", "bunx", "pnpm", "uvx"];

impl Acp {
    pub(super) async fn described(&self) -> String {
        let name = self.label.as_ref().unwrap_or(&self.id);
        let mut report = Report::new(&format!("{name} (ACP)"));
        report.row("Provider ID", &self.id);
        let words =
            |launch: &Launch| [std::slice::from_ref(&launch.program), &launch.arguments].concat();
        report.row("Configured command", &words(&self.launch).join(" "));
        report.row("Launcher binary", &self.launch.program);
        report.place(&self.launch);
        let printer = Launch {
            arguments: before_version(&self.launch),
            ..self.launch.clone()
        };
        report.version(&printer).await;
        let question = [words(&printer), vec!["--version".into()]].concat();
        report.row("Version command", &question.join(" "));
        self.try_out(&mut report).await;
        report.text()
    }

    async fn try_out(&self, report: &mut Report) {
        let launch = self.asked();
        let home = launch.variable("HOME").unwrap_or_else(|| "/".into());
        let home = home.to_string_lossy();
        let begun = Instant::now();
        let started = if launch.find().is_some() {
            Server::spawn(&launch, Some(&home), Errors::Explained)
        } else {
            let why = format!("Error: spawn {} ENOENT", launch.program);
            Err(ProviderError(why))
        };
        report.row("ACP spawn", &outcome(begun, "", started.as_ref().err()));
        let Ok((server, mut incoming)) = started else {
            report.row("ACP cleanup", &outcome(Instant::now(), "", None::<&str>));
            return;
        };
        let begun = Instant::now();
        let introduced = server.introduce(&mut incoming, abilities(&Map::new()));
        let introduced = in_time("initialize", introduced).await;
        report.row(
            "ACP initialize",
            &outcome(begun, "", introduced.as_ref().err()),
        );
        let mut used = None;
        if let Ok(about) = &introduced {
            let begun = Instant::now();
            let tried = in_time("session/new", opened(&server, &mut incoming, &home)).await;
            let found = tried.as_ref().map(|opened| Offer::new(opened).catalog());
            let found = found.map_or_else(
                |_| String::new(),
                |found| {
                    format!(
                        "; models={}; modes={}",
                        found.models.len(),
                        found.modes.len()
                    )
                },
            );
            report.row(
                "ACP session/new",
                &outcome(begun, &found, tried.as_ref().err()),
            );
            used = tried.ok().map(|opened| (about, opened));
        }
        let begun = Instant::now();
        if let Some((about, opened)) = used {
            leave(&server, about, &opened).await;
        }
        server.close().await;
        let cleaned = outcome(begun, "", None::<&str>);
        // An agent that ended before it introduced itself has said its last words already.
        let early = introduced.err().and_then(|error| {
            let (_, words) = error.0.split_once('\n')?;
            Some(words.to_owned())
        });
        let words = tokio::time::timeout(WORDS_LIMIT, last_words(&mut incoming)).await;
        let words = words.ok().flatten().or(early).unwrap_or_default();
        if !words.trim().is_empty() {
            report.row("ACP stderr", &shortened(&words));
        }
        report.row("ACP cleanup", &cleaned);
    }
}

/// What the program wrote for people. `None` if its end was told before.
async fn last_words(incoming: &mut UnboundedReceiver<Incoming>) -> Option<String> {
    while let Some(message) = incoming.recv().await {
        if let Incoming::Ended(end) = message {
            return Some(end.words);
        }
    }
    None
}

async fn in_time(
    step: &str,
    answer: impl Future<Output = Result<Value, ProviderError>>,
) -> Result<Value, ProviderError> {
    let answer = tokio::time::timeout(STEP_LIMIT, answer).await;
    answer.unwrap_or_else(|_| {
        let limit = STEP_LIMIT.as_millis();
        Err(ProviderError(format!(
            "ACP {step} timed out after {limit}ms"
        )))
    })
}

/// How a step went that began then. `found` is what else to say about it.
fn outcome(begun: Instant, found: &str, error: Option<impl Display>) -> String {
    match error {
        Some(error) => format!("error: {error}"),
        None => format!("ok ({}ms{found})", begun.elapsed().as_millis()),
    }
}

/// The arguments that say which program to ask for its version. Only the ones of a program that
/// starts another one matter.
fn before_version(launch: &Launch) -> Vec<String> {
    if !RUNNERS.contains(&launch.program.as_str()) {
        return vec![];
    }
    let mut words = launch.arguments.iter().peekable();
    let mut kept: Vec<String> = words
        .next_if(|word| *word == "dlx")
        .cloned()
        .into_iter()
        .collect();
    while let Some(word) = words.next() {
        kept.push(word.clone());
        if word == "--package" || word == "-p" {
            kept.extend(words.next().cloned());
        } else if !word.starts_with('-') {
            break;
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_package_of_a_runner_is_asked_for_its_version() {
        let kept = |command: &str| {
            let command = command.split(' ').map(Into::into).collect();
            before_version(&Launch::new("", Some(command), Default::default())).join(" ")
        };
        assert_eq!(kept("agent acp --x"), "");
        assert_eq!(kept("npx -y tool@1 acp --x"), "-y tool@1");
        assert_eq!(
            kept("npx --package some -p other tool acp"),
            "--package some -p other tool"
        );
        assert_eq!(kept("pnpm dlx tool acp"), "dlx tool");
        assert_eq!(kept("uvx -p"), "-p");
    }
}
