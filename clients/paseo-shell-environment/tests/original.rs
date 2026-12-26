//! Asks made-up shells for their variables, as Paseo's desktop app does.
//!
//! `clients/compare/record-login-shell.mjs` made the stories. `PASEO_STORIES` names a file with others.

use std::time::Duration;

use paseo_shell_environment::{
    Attempt, End, Printer, Ran, Reason, Runner, Seeker, System, Variables,
};
use serde::Deserialize;

const MARK: &str = "0123456789ab";

#[derive(Deserialize)]
struct Story {
    platform: String,
    own: Variables,
    known: Option<String>,
    asked: Vec<Asked>,
    reasons: Vec<String>,
    applied: bool,
    variables: Variables,
}

#[derive(Deserialize)]
struct Asked {
    shell: String,
    name: Option<String>,
    args: Vec<String>,
    variables: Variables,
    time: u64,
    end: String,
    output: String,
    stderr: String,
    took: u64,
}

struct Shells<'a> {
    now: Duration,
    left: std::slice::Iter<'a, Asked>,
}

impl Runner for Shells<'_> {
    fn now(&self) -> Duration {
        self.now
    }

    fn run(&mut self, attempt: &Attempt) -> Ran {
        let asked = self.left.next().expect("one more attempt");
        let mut own = attempt.clone();
        let command = own.arguments.last_mut().unwrap();
        *command = command
            .replace("'/app' --print '0123456789ab'", "PRINT")
            .replace(MARK, "MARK");
        let expected = Attempt {
            shell: asked.shell.clone(),
            name: asked.name.clone(),
            arguments: asked.args.clone(),
            variables: asked.variables.clone(),
            time: Duration::from_millis(asked.time),
        };
        assert_eq!(own, expected);
        self.now += Duration::from_millis(asked.took);
        Ran {
            end: match &*asked.end {
                "fine" => End::Exit(0),
                "code" => End::Exit(3),
                "signal" => End::Signal,
                "late" => End::Late,
                _ => End::NotStarted("ENOENT".into()),
            },
            output: asked.output.replace("MARK", MARK),
            errors: asked.stderr.clone(),
        }
    }
}

fn compare(story: &Story) {
    let printer = Printer {
        program: "/app".into(),
        arguments: vec!["--print".into()],
    };
    let seeker = Seeker {
        system: match &*story.platform {
            "darwin" => System::MacOs,
            _ => System::Linux,
        },
        own: &story.own,
        shell: story.known.as_deref(),
        printer: &printer,
        mark: MARK,
    };
    let mut shells = Shells {
        now: Duration::from_secs(1),
        left: story.asked.iter(),
    };
    let answer = seeker.ask(&mut shells);
    assert_eq!(shells.left.len(), 0);
    let reasons = answer.failures.iter().map(|failure| match failure.reason {
        Reason::Late => "timeout",
        Reason::NotStarted(_) => "spawn-error",
        Reason::Signal => "signal",
        Reason::Exit(_) => "non-zero-exit",
        Reason::SaidNothing => "no-stdout",
        Reason::NoVariables => "marker-missing",
        Reason::Unreadable => "json-parse",
    });
    assert_eq!(reasons.collect::<Vec<_>>(), story.reasons);
    let failed = story.asked.iter().take(story.reasons.len());
    let errors = failed.map(|asked| &asked.stderr);
    assert!(answer.failures.iter().map(|one| &one.errors).eq(errors));
    assert_eq!(answer.is_from_shell, story.applied);
    assert_eq!(answer.variables, story.variables);
}

#[test]
fn it_asks_the_shell_as_the_original_does() {
    let other = std::env::var("PASEO_STORIES").ok();
    let other = other.map(|file| std::fs::read_to_string(file).unwrap());
    let stories = other
        .as_deref()
        .unwrap_or(include_str!("original-stories.jsonl"));
    for (number, story) in stories.lines().enumerate() {
        println!("story {number}");
        compare(&serde_json::from_str(story).unwrap());
    }
}
