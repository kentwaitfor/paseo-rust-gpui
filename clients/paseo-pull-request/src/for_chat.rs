//! What an agent is given of a pull request, as text.

use paseo_protocol::{CheckoutCheckDetails, CheckoutCheckDetailsAnnotationsItem as Annotation};

use crate::check::{Check, Runs};
use crate::entry::{Entry, Thread, entries};
use crate::message::{Message, MessageKind};
use crate::request::PullRequest;
use crate::text::trim;

/// A part of a pull request, ready to go with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForChat {
    pub kind: ForChatKind,
    /// The same part always has the same one.
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub text: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForChatKind {
    Comment,
    Review,
    Check,
}

fn first_large(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

/// `Some` for what a person can read.
fn text(told: Option<&Option<String>>) -> Option<&str> {
    told?.as_deref().filter(|text| !text.is_empty())
}

impl PullRequest {
    fn part(&self, kind: ForChatKind, id: &str, title: String, text: String, url: &str) -> ForChat {
        ForChat {
            kind,
            id: format!("{}:{id}", self.number),
            title,
            subtitle: format!("{} {}", self.sign(), self.title),
            text,
            url: url.into(),
        }
    }

    /// What all texts begin with.
    fn start(&self, what: &str) -> Vec<String> {
        let noun = self.forge.change_request();
        let large = first_large(noun);
        vec![
            format!("{} {noun} {what}", self.forge.name()),
            format!("{large}: {} {}", self.sign(), self.title),
            format!("{large} URL: {}", self.url),
        ]
    }

    /// `None` if there is nothing in it for an agent.
    pub fn message_for_chat(&self, message: &Message) -> Option<ForChat> {
        if !message.is_for_chat() {
            return None;
        }
        let (kind, what) = match message.kind {
            MessageKind::Comment(_) => (ForChatKind::Comment, "comment"),
            MessageKind::Review(_) => (ForChatKind::Review, "review"),
        };
        let mut lines = self.start(what);
        lines.push(format!("URL: {}", message.url));
        lines.push(format!("Author: {}", message.author));
        lines.extend(message.verdict().map(|one| format!("State: {}", one.id())));
        lines.push(format!("Created: {}", message.age));
        lines.extend(
            message
                .place()
                .map(|place| format!("Location: {}", place.details())),
        );
        let body = trim(&message.body);
        if !body.is_empty() {
            lines.extend([String::new(), body.into()]);
        }
        let author = message.author.clone();
        Some(self.part(kind, &message.id, author, lines.join("\n"), &message.url))
    }

    /// All of a thread in one.
    pub fn thread_for_chat(&self, thread: &Thread) -> Option<ForChat> {
        let said: Vec<_> = thread
            .messages()
            .filter(|message| message.has_body())
            .map(|one| format!("{} ({}):\n{}", one.author, one.age, trim(&one.body)))
            .collect();
        if said.is_empty() {
            return None;
        }
        let url = &thread.root.url;
        let place = thread.place();
        let label = place.map(|place| place.label());
        let mut lines = self.start("review thread");
        lines.push(format!("URL: {url}"));
        lines.extend(label.as_ref().map(|label| format!("Location: {label}")));
        if let Some(is_resolved) = place.and_then(|place| place.is_resolved) {
            let state = if is_resolved {
                "resolved"
            } else {
                "unresolved"
            };
            lines.push(format!("Thread state: {state}"));
        }
        if thread.is_outdated() {
            lines.push("Note: this thread is outdated (the code it refers to has changed)".into());
        }
        lines.extend([String::new(), said.join("\n\n---\n\n")]);
        let title = label.unwrap_or_else(|| "Discussion thread".into());
        Some(self.part(
            ForChatKind::Comment,
            &thread.id,
            title,
            lines.join("\n"),
            url,
        ))
    }

    /// All that people wrote, but not what is resolved.
    pub fn all_for_chat(&self) -> Vec<ForChat> {
        let mut parts = vec![];
        for entry in entries(&self.messages) {
            let threads = match entry {
                Entry::Single(message) => {
                    parts.extend(self.message_for_chat(&message));
                    continue;
                }
                Entry::Review { review, threads } => {
                    parts.extend(self.message_for_chat(&review));
                    threads
                }
                Entry::Thread(thread) => vec![thread],
            };
            let open = threads
                .iter()
                .filter(|thread| thread.is_resolved() != Some(true));
            parts.extend(open.filter_map(|thread| self.thread_for_chat(thread)));
        }
        parts
    }

    /// `details` are what the host tells about it, if it does.
    pub fn check_for_chat(&self, check: &Check, details: Option<&CheckoutCheckDetails>) -> ForChat {
        let mut lines = self.start("check");
        lines.push(format!("Check: {}", check.name));
        lines.push(format!("Status: {}", check.status.id()));
        let conclusion = details.and_then(|told| text(told.conclusion.as_ref()));
        lines.extend(conclusion.map(|text| format!("Conclusion: {text}")));
        lines.push(format!("Check URL: {}", check.url));
        let place = details.and_then(|told| {
            let of = |url: &Option<Option<String>>| url.clone().flatten();
            of(&told.details_url).or_else(|| of(&told.url))
        });
        let shown = place.as_deref().filter(|url| !url.is_empty());
        lines.extend(shown.map(|url| format!("Details URL: {url}")));
        if let Some(details) = details {
            tell_details(&mut lines, details);
            if details.truncated == Some(true) {
                let name = self.forge.name();
                lines.extend([
                    String::new(),
                    format!("Note: Check details were truncated by {name}/API or local caps."),
                ]);
            }
        }
        let id = match check.runs {
            Runs {
                check: Some(id), ..
            } => format!("check-run:{id}"),
            _ => format!("check:{}", check.name),
        };
        let url = place.as_deref().unwrap_or(&check.url);
        let name = check.name.clone();
        self.part(ForChatKind::Check, &id, name, lines.join("\n"), url)
    }
}

fn tell_details(lines: &mut Vec<String>, details: &CheckoutCheckDetails) {
    if let Some(Some(output)) = &details.output {
        let title = text(output.title.as_ref());
        lines.extend(title.map(|text| format!("Output title: {text}")));
        let summary = text(output.summary.as_ref());
        lines.extend(summary.map(|text| format!("Output summary: {text}")));
        if let Some(text) = text(output.text.as_ref()) {
            lines.extend(["Output text:".into(), text.into()]);
        }
    }
    let annotations = details.annotations.as_deref().unwrap_or_default();
    if !annotations.is_empty() {
        lines.extend([String::new(), "Annotations:".into()]);
        lines.extend(annotations.iter().map(annotation));
    }
    let jobs = details.failed_jobs.as_deref().unwrap_or_default();
    if !jobs.is_empty() {
        lines.extend([String::new(), "Failed jobs:".into()]);
    }
    for job in jobs {
        let of = |told: &Option<Option<String>>| told.clone().flatten();
        let end = of(&job.conclusion).or_else(|| of(&job.status));
        let end = end.unwrap_or_else(|| "unknown".into());
        lines.push(format!("- {}: {end}", job.name));
        lines.extend(text(job.url.as_ref()).map(|url| format!("  {url}")));
        if let Some(log) = job.log_tail.as_deref().filter(|log| !log.is_empty()) {
            lines.push("  ```".into());
            lines.extend(log.split('\n').map(|line| format!("  {line}")));
            lines.push("  ```".into());
        }
        if job.log_truncated == Some(true) {
            lines.push("  Log tail truncated to the latest capped lines.".into());
        }
    }
}

fn annotation(told: &Annotation) -> String {
    let some = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    let place = some(&told.path).map_or_else(
        || "unknown location".into(),
        |path| match (&told.start_line, &told.end_line) {
            (Some(start), Some(end)) => format!("{path}:{}-{}", start.0, end.0),
            (Some(start), None) => format!("{path}:{}", start.0),
            (None, _) => path,
        },
    );
    let level = some(&told.annotation_level).map_or_else(String::new, |level| format!(" {level}"));
    let message = some(&told.message).map_or_else(String::new, |message| format!(": {message}"));
    format!("- {place}{level}{message}")
}
