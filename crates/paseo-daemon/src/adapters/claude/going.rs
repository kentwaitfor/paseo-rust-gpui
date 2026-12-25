//! Follows the commands and other work that Claude Code keeps running between turns. It tells the
//! whole list with each change. Helpers and workflows are not in ours, because they have cards of
//! their own.

use std::collections::{HashMap, HashSet};

use paseo_core::agents::Work;
use serde_json::Value;
use tokio::sync::oneshot;

use super::setup::Version;
use super::subagents::{HELPER, WORKFLOW};
use crate::providers::ProviderError;

/// The first version that tells everything about it.
const TELLS_ALL: Version = Version(2, 1, 292);

/// The tools that set and take away timers.
const TIMER_TOOLS: [&str; 3] = ["CronCreate", "CronDelete", "ScheduleWakeup"];

/// What one `claude` process runs.
#[derive(Default)]
pub struct Going {
    /// `None` until it is sure that Claude Code tells about it.
    told: Option<Vec<Work>>,
    is_sure: bool,
    tasks: Vec<Value>,
    /// The call that started each task.
    calls: HashMap<String, String>,
    /// The calls that watch something.
    monitors: HashSet<String>,
    looks: HashMap<String, Looks>,
    /// The process got a message, or began to work by itself.
    is_used: bool,
    /// It said that it began to work.
    began: bool,
    /// Tasks whose end Claude has not heard of. It begins a turn then.
    unheard: HashSet<String>,
    /// There are timers that end with the process.
    has_timers: bool,
    /// Claude changed them. It tells at the end of the turn, unless that is interrupted.
    timers_changed: bool,
    /// The process ended by itself.
    is_lost: bool,
    /// Who waits for the end of a task that the user stopped.
    stops: HashMap<String, oneshot::Sender<String>>,
}

/// What a call says about its command.
struct Looks {
    description: Option<String>,
    command: Option<String>,
}

impl Going {
    /// Whether somebody got a list.
    pub fn is_told(&self) -> bool {
        self.told.is_some()
    }

    /// What is left of a process that ended by itself. As in Paseo, nobody knows then what it
    /// did, until the next one starts.
    pub fn lost() -> Self {
        Self {
            is_lost: true,
            ..Self::default()
        }
    }

    pub fn is_lost(&self) -> bool {
        self.is_lost
    }

    /// The process gets a message.
    pub fn asked(&mut self) {
        self.is_used = true;
    }

    /// The process has no message any more. That makes no difference if it began with it.
    pub fn taken_back(&mut self) {
        self.is_used = self.began;
    }

    /// Takes over how many timers there are at the end of a turn. An older Claude Code does not
    /// tell. As in Paseo, there are as many as before then.
    pub fn stops(&mut self, timers: Option<u64>) {
        self.timers_changed = false;
        if let Some(count) = timers {
            self.has_timers = count > 0;
        }
    }

    /// Whether nothing ends with the process. One that worked and does not tell about its tasks can
    /// have some.
    pub fn can_stop(&self) -> bool {
        if self.is_lost {
            return false;
        }
        if !self.is_sure {
            return !self.is_used;
        }
        let has_timers = self.has_timers || self.timers_changed;
        !has_timers && self.tasks.is_empty() && self.unheard.is_empty()
    }

    /// Gets how a task ends that the user stops.
    pub fn stop(&mut self, task: &str) -> Result<oneshot::Receiver<String>, ProviderError> {
        let error = |text: &str| Err(ProviderError(text.into()));
        let all = if self.is_sure { self.all() } else { vec![] };
        if !all.iter().any(|work| work.id == task && work.can_stop) {
            return error("Background work is no longer available");
        }
        if self.stops.get(task).is_some_and(|stop| !stop.is_closed()) {
            return error("Stop is already pending");
        }
        let (sender, ended) = oneshot::channel();
        self.stops.insert(task.into(), sender);
        Ok(ended)
    }

    /// The whole list, if the message changed it.
    pub fn look(&mut self, message: &Value) -> Option<Vec<Work>> {
        match message["type"].as_str()? {
            "assistant" => {
                let blocks = message["message"]["content"].as_array()?;
                for block in blocks.iter().filter(|block| block["type"] == "tool_use") {
                    self.called(block);
                }
            }
            "stream_event" => {
                let event = &message["event"];
                let block = &event["content_block"];
                let is_call = event["type"] == "content_block_start" && block["type"] == "tool_use";
                // The rest of the call comes later.
                if !is_call || block["name"] != "Monitor" {
                    return None;
                }
                self.monitors.extend(words(&block["id"]));
            }
            "system" => match message["subtype"].as_str()? {
                "init" => {
                    let version = message["claude_code_version"].as_str();
                    let version = version.and_then(Version::parse);
                    self.is_sure |= version.is_some_and(|version| version >= TELLS_ALL);
                    self.is_used = true;
                    self.began = true;
                }
                "background_tasks_changed" => {
                    self.is_sure = true;
                    self.tasks = message["tasks"].as_array().cloned().unwrap_or_default();
                    let ids = self.tasks.iter().filter_map(|task| words(&task["task_id"]));
                    self.unheard.extend(ids);
                }
                "task_started" => {
                    let call = words(&message["tool_use_id"])?;
                    self.calls.insert(words(&message["task_id"])?, call);
                }
                "task_notification" => {
                    let task = message["task_id"].as_str()?;
                    self.unheard.remove(task);
                    if let Some(stop) = self.stops.remove(task) {
                        // The user can have stopped waiting.
                        drop(stop.send(words(&message["status"]).unwrap_or_default()));
                    }
                    return None;
                }
                _ => return None,
            },
            _ => return None,
        }
        let all = self.is_sure.then(|| self.all())?;
        let is_new = self.told.as_ref() != Some(&all);
        is_new.then(|| self.told.insert(all).clone())
    }

    fn called(&mut self, block: &Value) {
        let Some(id) = words(&block["id"]) else {
            return;
        };
        match block["name"].as_str() {
            Some("Monitor") => {
                self.monitors.insert(id.clone());
            }
            Some("Bash") => {}
            Some(name) if TIMER_TOOLS.contains(&name) => {
                self.timers_changed = true;
                return;
            }
            _ => return,
        }
        let input = &block["input"];
        let looks = Looks {
            description: words(&input["description"]),
            command: words(&input["command"]),
        };
        self.looks.insert(id, looks);
    }

    fn all(&self) -> Vec<Work> {
        let own = |task: &&Value| {
            ![HELPER, WORKFLOW]
                .map(Some)
                .contains(&task["task_type"].as_str())
        };
        let work = |task: &Value| {
            let id = task["task_id"].as_str()?;
            let call = self.calls.get(id);
            let looks = call.and_then(|call| self.looks.get(call));
            let is_monitor = call.is_some_and(|call| self.monitors.contains(call));
            let kind = match task["task_type"].as_str() {
                _ if is_monitor => "monitor",
                Some("local_bash") => "shell",
                _ => "other",
            };
            let described = looks.and_then(|looks| looks.description.clone());
            Some(Work {
                id: id.into(),
                kind: kind.into(),
                description: described.or_else(|| words(&task["description"])),
                command: looks.and_then(|looks| looks.command.clone()),
                can_stop: task["task_type"] == "local_bash",
            })
        };
        self.tasks.iter().filter(own).filter_map(work).collect()
    }
}

/// A text that says something, without the space around it.
fn words(value: &Value) -> Option<String> {
    let text = value.as_str().map(str::trim);
    text.filter(|text| !text.is_empty()).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn started(task: &str, call: &str) -> Value {
        json!({ "type": "system", "subtype": "task_started", "task_id": task, "tool_use_id": call })
    }

    fn tasks(all: &Value) -> Value {
        json!({ "type": "system", "subtype": "background_tasks_changed", "tasks": all })
    }

    fn call(name: &str, id: &str, input: &Value) -> Value {
        let block = json!({ "type": "tool_use", "id": id, "name": name, "input": input });
        json!({ "type": "assistant", "message": { "content": [block] } })
    }

    fn shown(work: &[Work]) -> Vec<String> {
        let shown = work.iter().map(|work| {
            let words = [&work.description, &work.command];
            let words = words.map(|text| text.as_deref().unwrap_or("-"));
            format!("{} {}: {}", work.kind, work.id, words.join(", "))
        });
        shown.collect()
    }

    #[test]
    fn only_a_version_that_tells_all_has_a_list_from_the_start() {
        assert_eq!(Going::default().look(&init("2.1.291")), None);
        let mut going = Going::default();
        assert_eq!(going.look(&init("2.1.292")), Some(vec![]));
        assert_eq!(going.look(&init("2.1.292")), None);
        assert_eq!(going.look(&tasks(&json!([]))), None);
        // An older one counts as soon as it tells about its work.
        assert_eq!(Going::default().look(&tasks(&json!([]))), Some(vec![]));
    }

    fn init(version: &str) -> Value {
        json!({ "type": "system", "subtype": "init", "claude_code_version": version })
    }

    fn told_the_end(task: &str) -> Value {
        json!({ "type": "system", "subtype": "task_notification", "task_id": task })
    }

    #[test]
    fn work_and_news_about_its_end_keep_the_process() {
        let mut going = Going::default();
        going.look(&init("2.1.292"));
        assert!(going.can_stop());
        let running = json!([
            { "task_id": "shell", "task_type": "local_bash" },
            { "task_id": "helper", "task_type": "local_agent" },
        ]);
        going.look(&tasks(&running));
        assert!(!going.can_stop());
        going.look(&tasks(&json!([])));
        assert!(!going.can_stop());
        going.look(&told_the_end("shell"));
        assert!(!going.can_stop());
        going.look(&told_the_end("helper"));
        assert!(going.can_stop());
    }

    #[test]
    fn a_process_that_does_not_tell_about_its_work_stays_once_it_was_used() {
        let mut going = Going::default();
        assert!(going.can_stop());
        going.asked();
        assert!(!going.can_stop());
        going.taken_back();
        assert!(going.can_stop());

        going.asked();
        going.look(&init("2.1.220"));
        going.taken_back();
        assert!(!going.can_stop());
        going.look(&tasks(&json!([])));
        assert!(going.can_stop());
        assert!(!Going::lost().can_stop());
    }

    #[test]
    fn timers_keep_the_process() {
        let mut going = Going::default();
        going.look(&init("2.1.321"));
        going.stops(Some(1));
        assert!(!going.can_stop());
        going.stops(None);
        assert!(!going.can_stop());
        going.stops(Some(0));
        assert!(going.can_stop());

        // A turn that is interrupted does not tell what became of them.
        for name in TIMER_TOOLS {
            going.look(&call(name, "c", &json!({})));
            assert!(!going.can_stop());
            going.stops(None);
            assert!(going.can_stop());
        }
    }

    #[test]
    fn who_stops_a_task_hears_how_it_ended() {
        let mut going = Going::default();
        let running = json!([
            { "task_id": "t1", "task_type": "local_bash" },
            { "task_id": "t2", "task_type": "remote" },
        ]);
        going.look(&tasks(&running));
        let error = |stop: Result<_, ProviderError>| stop.err().unwrap().0;
        assert_eq!(
            error(going.stop("t2")),
            "Background work is no longer available"
        );
        let mut ended = going.stop("t1").unwrap();
        assert_eq!(error(going.stop("t1")), "Stop is already pending");
        assert!(ended.try_recv().is_err());
        going.look(&json!({
            "type": "system", "subtype": "task_notification", "task_id": "t1",
            "status": "completed",
        }));
        assert_eq!(ended.try_recv().as_deref(), Ok("completed"));
        // Somebody who gave up is not in the way of the next one.
        drop(going.stop("t1").unwrap());
        assert!(going.stop("t1").is_ok());
    }

    #[test]
    fn a_task_looks_like_the_call_that_started_it() {
        let mut going = Going::default();
        going.look(&call("Bash", "c1", &json!({ "command": " npm start " })));
        going.look(&started("t1", "c1"));
        let running = json!([
            { "task_id": "t1", "task_type": "local_bash", "description": "Serve" },
            { "task_id": "t2", "task_type": "local_bash" },
            { "task_id": "t3", "task_type": "remote" },
            { "task_id": "t4", "task_type": "local_agent" },
            { "task_id": "t5", "task_type": "local_workflow" },
        ]);
        let work = going.look(&tasks(&running)).unwrap();
        let expected = [
            "shell t1: Serve, npm start",
            "shell t2: -, -",
            "other t3: -, -",
        ];
        assert_eq!(shown(&work), expected);

        // What is known about a call can also come after the list.
        assert_eq!(going.look(&started("t2", "c2")), None);
        let watch = json!({ "command": "tail -f log", "description": "Watch" });
        let work = going.look(&call("Monitor", "c2", &watch)).unwrap();
        assert_eq!(shown(&work)[1], "monitor t2: Watch, tail -f log");
    }
}
