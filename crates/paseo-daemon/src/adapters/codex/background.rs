//! Finds the commands that Codex keeps running after a turn. Codex does not tell when one of them
//! ends, so it is asked.

use std::collections::HashSet;
use std::sync::{Mutex, Weak};
use std::time::Duration;

use paseo_core::agents::Work;
use serde_json::{Value, json};
use tokio::sync::watch;

use super::Talk;
use super::conversation::text;
use super::server::Server;
use crate::adapters::child::{Refusal, lock};
use crate::providers::{Event, ProviderError, What};

/// How soon Codex is asked again while something runs, or after it could not say.
const AGAIN: Duration = Duration::from_secs(5);
const ANSWER_LIMIT: Duration = Duration::from_secs(10);
/// How long a command may take to go away after Codex ended it.
const CONFIRM_LIMIT: Duration = Duration::from_secs(15);
/// An older Codex does not know the question.
const METHOD_NOT_FOUND: i64 = -32601;

/// The commands of a turn that still runs. These are no background work.
#[derive(Default)]
struct Own {
    items: HashSet<String>,
    processes: HashSet<String>,
}

/// As in Paseo, what helpers leave running is not in it.
pub struct Background {
    /// The conversation is the last one. Those before it are the ones that it left with work going
    /// on. See [`Background::follow`].
    threads: Mutex<Vec<String>>,
    own: Mutex<Own>,
    /// Says that the list can be different now.
    changed: watch::Sender<()>,
    /// The ids of what goes on, as last told.
    listed: watch::Sender<Vec<String>>,
}

impl Background {
    pub fn new(thread: String) -> Self {
        Self {
            threads: Mutex::new(vec![thread]),
            own: Mutex::default(),
            changed: watch::Sender::new(()),
            listed: watch::Sender::default(),
        }
    }

    pub fn changes(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    /// The conversation goes on in another thread. What runs in the old one still counts.
    pub fn follow(&self, thread: String) {
        lock(&self.threads).push(thread);
        self.change();
    }

    /// The list can be different now.
    pub fn change(&self) {
        self.changed.send_replace(());
    }

    pub fn notice(&self, method: &str, params: &Value) {
        let thread = params["threadId"].as_str();
        let thread = thread.or(params["thread"]["id"].as_str());
        if thread.is_some_and(|thread| !self.is_current(thread)) {
            return;
        }
        let item = &params["item"];
        let is_command = item["type"] == "commandExecution";
        match method {
            "thread/started" => {}
            "turn/completed" => *lock(&self.own) = Own::default(),
            "item/started" if is_command => {
                let mut own = lock(&self.own);
                own.items.extend(text(&item["id"]));
                own.processes.extend(text(&item["processId"]));
            }
            "item/completed" if is_command => {}
            _ => return,
        }
        self.change();
    }

    fn is_current(&self, thread: &str) -> bool {
        lock(&self.threads)
            .last()
            .is_some_and(|last| last == thread)
    }

    fn is_own(&self, terminal: &Value) -> bool {
        let own = lock(&self.own);
        let is_in = |all: &HashSet<String>, name: &str| {
            let id = terminal[name].as_str();
            id.is_some_and(|id| all.contains(id))
        };
        is_in(&own.items, "itemId") || is_in(&own.processes, "processId")
    }

    /// Ends a command, and waits until Codex no longer lists it.
    pub async fn stop(&self, server: &Server, id: &str) -> Result<(), ProviderError> {
        let error = |text: &str| Err(ProviderError(format!("Background terminal {text}")));
        let mut listed = self.listed.subscribe();
        let origin: Result<[String; 2], _> = serde_json::from_str(id);
        let is_there = listed.borrow_and_update().iter().any(|known| known == id);
        let ([thread, process], true) = (origin.unwrap_or_default(), is_there) else {
            return error("is no longer available");
        };
        let params = json!({ "threadId": thread, "processId": process });
        let method = "thread/backgroundTerminals/terminate";
        let ended = server.ask_within(ANSWER_LIMIT, method, params).await?;
        if ended["terminated"] != true {
            return error("was not terminated");
        }
        self.change();
        let gone = listed.wait_for(|all| !all.iter().any(|known| known == id));
        match tokio::time::timeout(CONFIRM_LIMIT, gone).await {
            Ok(_) => Ok(()),
            Err(_) => error("confirmation timed out"),
        }
    }

    /// Asks for everything that goes on without a turn.
    async fn read(&self, talk: &Talk) -> Result<Vec<Work>, Refusal> {
        let threads = lock(&self.threads).clone();
        let mut all = vec![];
        for thread in &threads {
            let terminals = terminals(&talk.server, thread).await?;
            if terminals.is_empty() && !self.is_current(thread) {
                lock(&self.threads).retain(|other| other != thread);
            }
            let shown = terminals.iter().filter(|terminal| !self.is_own(terminal));
            all.extend(shown.map(|terminal| Work {
                id: json!([thread, terminal["processId"]]).to_string(),
                kind: "shell".into(),
                description: None,
                command: text(&terminal["command"]),
                can_stop: true,
            }));
        }
        Ok(all)
    }
}

/// Whether no thread of the server runs a command. An older Codex does not know the question, and
/// then nobody knows the answer.
pub async fn rests(server: &Server, thread: &str) -> Result<bool, ProviderError> {
    let unclear = || ProviderError("Codex did not say what runs in the background".into());
    let answer = server.ask_within(ANSWER_LIMIT, "thread/loaded/list", json!({}));
    let mut answer = answer.await?;
    let loaded: Vec<String> =
        serde_json::from_value(answer["data"].take()).map_err(|_| unclear())?;
    let others = loaded.iter().map(String::as_str);
    let others = others.filter(|other| *other != thread);
    let mut asked = HashSet::new();
    for thread in std::iter::once(thread).chain(others) {
        if !asked.insert(thread) {
            continue;
        }
        let params = json!({ "threadId": thread });
        let method = "thread/backgroundTerminals/list";
        let page = server.ask_within(ANSWER_LIMIT, method, params).await?;
        let terminals = page["data"].as_array().ok_or_else(unclear)?;
        match page.get("nextCursor") {
            Some(Value::Null) if terminals.is_empty() => {}
            Some(Value::Null | Value::String(_)) => return Ok(false),
            _ => return Err(unclear()),
        }
    }
    Ok(true)
}

/// The commands that a thread runs.
async fn terminals(server: &Server, thread: &str) -> Result<Vec<Value>, Refusal> {
    let mut all = vec![];
    let mut cursor = Value::Null;
    loop {
        let mut params = json!({ "threadId": thread });
        if !cursor.is_null() {
            params["cursor"] = cursor;
        }
        let method = "thread/backgroundTerminals/list";
        let mut page = server.ask_within(ANSWER_LIMIT, method, params).await?;
        let terminals = page["data"].as_array_mut().map(std::mem::take);
        all.extend(terminals.into_iter().flatten());
        cursor = page["nextCursor"].take();
        if !cursor.is_string() {
            return Ok(all);
        }
    }
}

/// Tells what runs until the conversation is over.
pub async fn watch(talk: Weak<Talk>, mut changed: watch::Receiver<()>) {
    // Whether to ask again without a change, and whether changes wait for that.
    let (mut again, mut failed) = (false, false);
    loop {
        if failed {
            tokio::time::sleep(AGAIN).await;
        } else {
            let sleep = async {
                match again {
                    true => tokio::time::sleep(AGAIN).await,
                    false => std::future::pending().await,
                }
            };
            tokio::select! {
                change = changed.changed() => if change.is_err() { return },
                () = sleep => {}
            }
        }
        loop {
            let Some(talk) = talk.upgrade() else { return };
            changed.mark_unchanged();
            let read = talk.background.read(&talk).await;
            failed = match read {
                // An answer from before a change says nothing.
                Ok(_) if changed.has_changed().unwrap_or(false) => continue,
                Ok(work) => {
                    again = !work.is_empty();
                    let ids = work.iter().map(|work| work.id.clone()).collect();
                    let what = What::Background(Some(work));
                    let turn = String::new();
                    talk.publish(vec![Event { turn, what }]).await;
                    talk.background.listed.send_replace(ids);
                    false
                }
                Err(
                    Refusal::Ended
                    | Refusal::Lost(_)
                    | Refusal::Refused {
                        code: METHOD_NOT_FOUND,
                        ..
                    },
                ) => return,
                Err(error) => {
                    tracing::debug!(%error, "Codex cannot say what runs in the background");
                    true
                }
            };
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::adapters::program::Launch;

    /// A Codex with the threads "own" and "other". `$1` is what it says about the commands of the
    /// other one.
    const PROGRAM: &str = r#"
while IFS= read -r line; do
  id=${line#*\"id\":}; id=${id%%[,\}]*}
  result='{}'
  case $line in
    *thread/loaded/list*) result='{"data":["own","other"]}' ;;
    *'"threadId":"own"'*) result='{"data":[],"nextCursor":null}' ;;
    *'"threadId":"other"'*) result=$1 ;;
    *'"initialized"'*) continue ;;
  esac
  printf '{"id":%s,"result":%s}\n' "$id" "$result"
done"#;

    async fn rests_with(others: &str) -> Result<bool, ProviderError> {
        let command = ["/bin/sh", "-c", PROGRAM, "codex", others];
        let command = command.map(str::to_owned).to_vec();
        let launch = Launch::new("codex", Some(command), BTreeMap::new());
        let (server, _incoming) = Server::start(&launch, &[]).await.unwrap().unwrap();
        rests(&server, "own").await
    }

    #[tokio::test]
    async fn codex_rests_only_if_no_thread_runs_a_command() {
        assert_eq!(
            rests_with(r#"{"data":[],"nextCursor":null}"#).await,
            Ok(true)
        );
        let busy = [
            r#"{"data":[{"processId":"1"}],"nextCursor":null}"#,
            r#"{"data":[],"nextCursor":"more"}"#,
        ];
        for others in busy {
            assert_eq!(rests_with(others).await, Ok(false));
        }
        for others in [r#"{"data":[]}"#, "{}"] {
            assert!(rests_with(others).await.is_err());
        }
    }

    #[test]
    fn a_command_of_the_turn_counts_only_after_it() {
        let background = Background::new("thread".into());
        let changes = background.changes();
        let command = json!({ "type": "commandExecution", "id": "c", "processId": "1" });
        let of = |thread: &str| json!({ "threadId": thread, "item": command });
        background.notice("item/started", &of("helper"));
        assert!(!changes.has_changed().unwrap());

        background.notice("item/started", &of("thread"));
        assert!(changes.has_changed().unwrap());
        // Older versions of Codex do not name the item.
        assert!(background.is_own(&json!({ "processId": "1" })));
        assert!(background.is_own(&json!({ "processId": "7", "itemId": "c" })));
        assert!(!background.is_own(&json!({ "processId": "7" })));

        background.notice("turn/completed", &json!({ "threadId": "thread" }));
        assert!(!background.is_own(&json!({ "processId": "1", "itemId": "c" })));
    }
}
