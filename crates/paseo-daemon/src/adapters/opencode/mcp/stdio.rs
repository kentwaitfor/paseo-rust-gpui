//! A tool server that is a program of the user.

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::Value;

use super::super::super::child::Refusal;
use super::super::super::program::{Language, Line, Program, command};
use super::sse::{problem, refused};
use super::{Heard, Problem, Way, canceled, hear, notice, request};

const END_LIMIT: Duration = Duration::from_secs(2);
/// The limits are with those who ask.
const LONG: Duration = Duration::from_secs(365 * 24 * 60 * 60);

pub struct Local {
    program: Arc<Program>,
}

impl Local {
    pub fn start<'a>(
        name: &str,
        arguments: &[String],
        cwd: &str,
        environment: impl Iterator<Item = (&'a String, &'a String)>,
    ) -> Result<Self, Problem> {
        let mut command = command(name);
        command
            .args(arguments)
            .current_dir(cwd)
            .env_clear()
            .envs(environment);
        let language = Language {
            name: "MCP server",
            read: |message| match hear(message) {
                Heard::Answer(id, answer) => Line::Reply(id, answer.map_err(refused)),
                Heard::Asked(answer) => Line::News(answer),
                Heard::Nothing => Line::Unknown,
            },
            ended: |_| Value::Null,
            lost: |_| Refusal::Ended,
        };
        let started = Program::start(command, language);
        let started = started.map_err(|error| Problem::Broken(error.0))?;
        let missing = || Problem::Broken(format!("{name} is not found"));
        let (program, mut asked) = started.ok_or_else(missing)?;
        let program = Arc::new(program);
        let own = Arc::downgrade(&program);
        tokio::spawn(async move {
            while let Some(answer) = asked.recv().await {
                let program = own.upgrade().filter(|_| !answer.is_null());
                if program.is_none_or(|program| program.send(&answer).is_err()) {
                    return;
                }
            }
        });
        Ok(Self { program })
    }
}

impl Way for Local {
    fn ask<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let mut asked = Asked {
                program: &self.program,
                id: 0,
            };
            let answer = self.program.ask(LONG, |id| {
                asked.id = id;
                request(id, method, params)
            });
            let answer = answer.await;
            asked.id = 0;
            answer.map_err(problem)
        })
    }

    fn tell<'a>(&'a self, method: &'a str, params: Value) -> BoxFuture<'a, Result<(), Problem>> {
        let told = self.program.send(&notice(method, params)).map_err(problem);
        Box::pin(async { told })
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.program.close(END_LIMIT))
    }
}

/// Tells the program if nobody waits for the answer any more. No request has the number 0.
struct Asked<'a> {
    program: &'a Program,
    id: u64,
}

impl Drop for Asked<'_> {
    fn drop(&mut self) {
        if self.id != 0 && self.program.send(&canceled(self.id)).is_err() {
            tracing::debug!("a tool server ended before a request was over");
        }
    }
}
