//! Commands that the daemon runs because the agent asks for it. The protocol calls them terminals.

use std::collections::{BTreeMap, HashMap};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Child;
use tokio::sync::watch;
use uuid::Uuid;

use super::server::Refused;
use super::tools::{Commands, Printed};
use crate::adapters::child::{ProcessGroup, lock};
use crate::adapters::program::{How, Launch};
use crate::adapters::starting::Start;

/// How long a command has to end by itself.
const END_LIMIT: Duration = Duration::from_secs(2);
/// How long the last output of an ended command may take. What it left running can hold it open.
const LAST_OUTPUT_LIMIT: Duration = Duration::from_millis(200);

pub struct Runner {
    cwd: String,
    /// What every command sees, besides what the agent adds.
    environment: BTreeMap<String, String>,
    all: Mutex<HashMap<String, Arc<Running>>>,
}

struct Running {
    output: Arc<Mutex<Output>>,
    end: watch::Receiver<Option<End>>,
    /// `None` if it did not start.
    process: Option<(Pid, Arc<ProcessGroup>)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum End {
    Ended(How),
    /// It never ran.
    Failed(String),
}

#[derive(Default)]
struct Output {
    bytes: Vec<u8>,
    /// Only so many bytes of the end are kept.
    limit: Option<usize>,
    cut: bool,
}

impl Output {
    fn add(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
        let Some(over) = self
            .limit
            .and_then(|limit| self.bytes.len().checked_sub(limit))
        else {
            return;
        };
        if over == 0 {
            return;
        }
        // A letter is kept whole or not at all.
        let rest = self.bytes[over..].iter();
        let inside = rest.take_while(|byte| **byte & 0xc0 == 0x80).count();
        self.bytes.drain(..over + inside);
        self.cut = true;
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

impl Runner {
    pub fn new(cwd: String, environment: BTreeMap<String, String>) -> Self {
        Self {
            cwd,
            environment,
            all: Mutex::default(),
        }
    }

    /// Every command that the agent did not let go of, for showing it.
    pub fn printed(&self) -> Commands {
        let all = lock(&self.all);
        let printed = all.iter().map(|(id, running)| {
            let exit_code = match &*running.end.borrow() {
                Some(End::Ended(How::Code(code))) => Some(*code),
                _ => None,
            };
            let output = lock(&running.output).text();
            (id.clone(), Printed { output, exit_code })
        });
        printed.collect()
    }

    pub fn start(&self, params: &Value) -> Result<Value, Refused> {
        let command = params["command"].as_str().unwrap_or_default();
        let arguments = params["args"].as_array().into_iter().flatten();
        let arguments = arguments.filter_map(Value::as_str).map(str::to_owned);
        let mut words = vec![command.to_owned()];
        words.extend(arguments);
        // Without arguments, the command can be a whole line for a shell.
        let is_line = words.len() == 1 && command.trim().contains(char::is_whitespace);
        if is_line {
            words = vec!["bash".into(), "-c".into(), command.into()];
        }
        let mut environment = self.environment.clone();
        for variable in params["env"].as_array().into_iter().flatten() {
            if let (Some(name), Some(value)) =
                (variable["name"].as_str(), variable["value"].as_str())
            {
                environment.insert(name.into(), value.into());
            }
        }
        let mut process = Launch::new(command, Some(words), environment).command();
        if is_line {
            process.env_remove("BASH_ENV");
        }
        process
            .current_dir(params["cwd"].as_str().unwrap_or(&self.cwd))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        let limit = params["outputByteLimit"]
            .as_u64()
            .filter(|limit| *limit > 0);
        let output = Output {
            limit: limit.and_then(|limit| limit.try_into().ok()),
            ..Output::default()
        };
        let (ended, end) = watch::channel(None);
        let (started, process) = match process.start() {
            Ok(child) => {
                let id = child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
                let process = id.map(|id| (id, Arc::new(ProcessGroup::new(id))));
                (Ok(child), process)
            }
            Err(error) => (Err(format!("{command} cannot start: {error}")), None),
        };
        let output = Arc::new(Mutex::new(output));
        match started {
            Ok(child) => {
                tokio::spawn(watch_over(child, Arc::clone(&output), ended));
            }
            Err(error) => {
                lock(&output).add(format!("{error}\n").as_bytes());
                ended.send_replace(Some(End::Failed(error)));
            }
        }
        let running = Running {
            output,
            end,
            process,
        };
        let id = Uuid::new_v4().to_string();
        lock(&self.all).insert(id.clone(), Arc::new(running));
        Ok(json!({ "terminalId": id }))
    }

    fn find(&self, params: &Value) -> Result<(String, Arc<Running>), Refused> {
        let id = params["terminalId"].as_str().unwrap_or_default();
        let found = lock(&self.all).get(id).cloned();
        let found = found.ok_or_else(|| Refused::Failed(format!("Unknown terminal '{id}'")))?;
        Ok((id.into(), found))
    }

    pub fn output(&self, params: &Value) -> Result<Value, Refused> {
        let (_, running) = self.find(params)?;
        let output = lock(&running.output);
        let mut told = json!({ "output": output.text(), "truncated": output.cut });
        if let Some(End::Ended(how)) = &*running.end.borrow() {
            told["exitStatus"] = status(how);
        }
        Ok(told)
    }

    /// Does not keep the command, so that it still ends when nobody needs the conversation.
    pub fn wait(&self, params: &Value) -> impl Future<Output = Result<Value, Refused>> + use<> {
        let end = self.find(params).map(|(_, running)| running.end.clone());
        async {
            match ended(end?).await {
                End::Ended(how) => Ok(status(&how)),
                End::Failed(error) => Err(Refused::Failed(error)),
            }
        }
    }

    pub async fn stop(&self, params: &Value) -> Result<Value, Refused> {
        let (_, running) = self.find(params)?;
        running.stop().await;
        Ok(json!({}))
    }

    /// The agent does not need it any more.
    pub async fn let_go(&self, params: &Value) -> Result<Value, Refused> {
        let (id, running) = self.find(params)?;
        running.stop().await;
        lock(&self.all).remove(&id);
        Ok(json!({}))
    }

    /// Whether a command runs.
    pub fn is_busy(&self) -> bool {
        let all = lock(&self.all);
        all.values().any(|running| running.end.borrow().is_none())
    }

    pub async fn stop_all(&self) {
        let all: Vec<_> = lock(&self.all)
            .drain()
            .map(|(_, running)| running)
            .collect();
        futures_util::future::join_all(all.iter().map(|running| running.stop())).await;
    }
}

impl Running {
    fn runs(&self) -> bool {
        self.end.borrow().is_none()
    }

    async fn stop(&self) {
        let Some((id, group)) = self.process.as_ref().filter(|_| self.runs()) else {
            return;
        };
        let noting = Arc::clone(group);
        // `ps` takes a moment.
        let noted = tokio::task::spawn_blocking(move || noting.note_descendants()).await;
        if let Err(error) = noted {
            tracing::error!(%error, "a command's own commands were not looked up");
        }
        if self.runs()
            && let Err(error) = kill_process_group(*id, Signal::TERM)
        {
            tracing::debug!(%error, "a command ended by itself");
        }
        group.wait_until_gone(END_LIMIT).await;
        ended(self.end.clone()).await;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some((_, group)) = self.process.as_ref().filter(|_| self.runs()) {
            group.kill();
        }
    }
}

async fn ended(mut end: watch::Receiver<Option<End>>) -> End {
    let ended = end.wait_for(Option::is_some).await;
    let ended = ended.ok().and_then(|end| end.clone());
    ended.unwrap_or_else(|| End::Failed("nobody watched it".into()))
}

async fn watch_over(
    mut child: Child,
    output: Arc<Mutex<Output>>,
    ended: watch::Sender<Option<End>>,
) {
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let output =
        tokio::spawn(async move { tokio::join!(keep(stdout, &output), keep(stderr, &output)) });
    let how = match child.wait().await {
        Ok(status) => status.into(),
        Err(error) => How::Unknown(error.to_string()),
    };
    if tokio::time::timeout(LAST_OUTPUT_LIMIT, output)
        .await
        .is_err()
    {
        tracing::debug!("a command left something running");
    }
    ended.send_replace(Some(End::Ended(how)));
}

async fn keep(from: Option<impl AsyncRead + Unpin>, output: &Mutex<Output>) {
    let Some(mut from) = from else { return };
    let mut bytes = [0; 8192];
    while let Ok(count @ 1..) = from.read(&mut bytes).await {
        lock(output).add(&bytes[..count]);
    }
}

fn status(how: &How) -> Value {
    let code = match how {
        How::Code(code) => Some(code),
        How::Signal(_) | How::Unknown(_) => None,
    };
    json!({ "exitCode": code, "signal": how.signal_name() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runner() -> Runner {
        Runner::new("/".into(), BTreeMap::from([("A".into(), "1".into())]))
    }

    #[tokio::test]
    async fn a_line_runs_in_a_shell_with_the_agents_environment() {
        let runner = runner();
        let env = json!([{ "name": "B", "value": "2" }]);
        let line = json!({ "command": "echo $A$B; pwd; exit 3", "env": env });
        let started = runner.start(&line).unwrap();
        let ended = runner.wait(&started).await.unwrap();
        assert_eq!(ended, json!({ "exitCode": 3, "signal": null }));
        let output = runner.output(&started).unwrap();
        assert_eq!(output["output"], "12\n/\n");
        assert_eq!(
            (&output["truncated"], &output["exitStatus"]),
            (&json!(false), &ended)
        );
        let id = started["terminalId"].as_str().unwrap();
        assert_eq!(runner.printed()[id].exit_code, Some(3));
        runner.let_go(&started).await.unwrap();
        let gone = Refused::Failed(format!("Unknown terminal '{id}'"));
        assert_eq!(runner.output(&started), Err(gone));
    }

    #[tokio::test]
    async fn a_command_can_be_stopped() {
        let runner = runner();
        let sleep = json!({ "command": "sleep", "args": ["60"] });
        let started = runner.start(&sleep).unwrap();
        assert!(runner.output(&started).unwrap().get("exitStatus").is_none());
        runner.stop(&started).await.unwrap();
        let ended = runner.wait(&started).await.unwrap();
        assert_eq!(ended, json!({ "exitCode": null, "signal": "SIGTERM" }));
    }

    #[tokio::test]
    async fn a_command_that_does_not_exist_says_so() {
        let runner = runner();
        let started = runner.start(&json!({ "command": "/nowhere/x" })).unwrap();
        assert!(matches!(
            runner.wait(&started).await,
            Err(Refused::Failed(_))
        ));
        let output = runner.output(&started).unwrap();
        assert!(
            output["output"]
                .as_str()
                .unwrap()
                .starts_with("/nowhere/x cannot start")
        );
    }

    #[test]
    fn only_the_end_of_a_long_output_is_kept() {
        let mut output = Output {
            limit: Some(4),
            ..Output::default()
        };
        output.add("ab".as_bytes());
        assert_eq!((&*output.text(), output.cut), ("ab", false));
        output.add("é€".as_bytes());
        assert_eq!((&*output.text(), output.cut), ("€", true));
    }
}
