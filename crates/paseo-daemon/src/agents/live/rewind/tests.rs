use std::sync::Mutex;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use paseo_core::agents::{About, Answer, Catalog, Change, Outcome, Prompt, Session};
use paseo_core::timeline::Part;
use tokio::sync::mpsc;

use super::*;
use crate::adapters::files::TestFolder;
use crate::adapters::storage::Storage;
use crate::agents::{Agents, Plan, When};
use crate::catalogs::{Catalogs, Known};
use crate::providers::{Changed, Event, Opened, Opening, Provider, ProviderError, What};

/// Keeps the messages also when the daemon restarts, and never says what a rewind removed.
#[derive(Clone, Default)]
struct Quiet(Arc<Mutex<Memory>>);

#[derive(Default)]
struct Memory {
    messages: Vec<String>,
    /// Says that it went back, but did not.
    lies: bool,
    /// Does not find its messages.
    forgets: bool,
}

struct QuietHandle(Quiet, mpsc::Sender<Event>);

impl Provider for Quiet {
    fn about(&self) -> About {
        About::default()
    }

    fn catalog<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        let (sender, events) = mpsc::channel(8);
        let mut session = opening.resume.unwrap_or_else(|| Session {
            id: "s".into(),
            ..Session::default()
        });
        session.capabilities.rewind_conversation = true;
        let handle = Arc::new(QuietHandle(self.clone(), sender));
        Box::pin(async {
            Ok(Opened {
                session,
                events,
                handle,
            })
        })
    }
}

impl Handle for QuietHandle {
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let messages = prompt.ids.clone();
            let name = format!("name of {}", messages.join(" "));
            self.0.0.lock().unwrap().messages.push(name.clone());
            let ended = What::Ended(Outcome::Completed {
                usage: None,
                metrics: vec![],
            });
            let text = prompt.text();
            let named = What::Named {
                messages,
                name,
                text,
            };
            for what in [named, ended] {
                let turn = turn.into();
                self.1.send(Event { turn, what }).await.unwrap();
            }
            Ok(())
        })
    }

    fn can_steer(&self) -> bool {
        false
    }

    fn steer<'a>(
        &'a self,
        _: &'a str,
        _: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        Box::pin(async { Ok(false) })
    }

    fn interrupt<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async { Ok(()) })
    }

    fn answer<'a>(
        &'a self,
        _: &'a str,
        _: &'a Answer,
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    fn change<'a>(&'a self, _: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(async { Ok(Changed::default()) })
    }

    fn rewind<'a>(
        &'a self,
        message: &'a str,
        _: Extent,
    ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
        Box::pin(async move {
            let mut memory = self.0.0.lock().unwrap();
            let place = memory.messages.iter().position(|name| name == message);
            let place = place.ok_or_else(|| ProviderError("no such message".into()))?;
            if !memory.lies {
                memory.messages.truncate(place);
            }
            Ok(Rewound::default())
        })
    }

    fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        let memory = self.0.0.lock().unwrap();
        let messages = if memory.forgets {
            vec![]
        } else {
            memory.messages.clone()
        };
        Box::pin(async { Ok(messages) })
    }
}

struct Test {
    agents: Agents,
    provider: Quiet,
    folder: TestFolder,
}

async fn load(provider: &Quiet, folder: &TestFolder) -> Agents {
    let provider: Arc<dyn Provider> = Arc::new(provider.clone());
    let storage = Storage::open(&folder.0).unwrap();
    let known = Known::new(IndexMap::from([("quiet".to_owned(), provider)]));
    let catalogs = Catalogs::new(known, "/".into(), Arc::default());
    Agents::load(Arc::new(catalogs), storage, Arc::default())
        .await
        .unwrap()
}

impl Test {
    /// An agent that was told these.
    async fn new(messages: &[&str]) -> Self {
        let (provider, folder) = (Quiet::default(), TestFolder::new());
        let agents = load(&provider, &folder).await;
        let plan = Plan {
            id: "a".into(),
            provider: "quiet".into(),
            cwd: "/".into(),
            ..Plan::default()
        };
        agents.create(plan).await.unwrap();
        let test = Self {
            agents,
            provider,
            folder,
        };
        for message in messages {
            assert_eq!(test.say(message).await, None);
        }
        test
    }

    /// The error of the turn, if there is one.
    async fn say(&self, message: &str) -> Option<String> {
        let sent = self.agents.send("a", message, Some(message), When::Now);
        if let Err(error) = sent.await {
            return Some(error.to_string());
        }
        let agent = self.agents.finish("a", None).await.unwrap().agent;
        agent.last_error
    }

    async fn rewind(&self, message: &str) -> Result<(), String> {
        let done = self.agents.rewind("a", message, Extent::Conversation, None);
        done.await.map_err(|error| error.to_string())
    }

    async fn said(&self) -> Vec<String> {
        let read = self.agents.read("a", Part::Latest, None, 0, false, true);
        let entries = read.await.unwrap().page.entries.into_iter();
        let said = entries.filter_map(|entry| match entry.item {
            Item::UserMessage { text, .. } => Some(text),
            _ => None,
        });
        said.collect()
    }

    /// Stops the daemon in the middle of a rewind to before the message, and starts it again.
    async fn stop_in_rewind(self, message: &str, cut: Option<Cut>) -> Self {
        let Self {
            agents,
            provider,
            folder,
        } = self;
        let target = agents.look("a", |_, history| {
            Ok(history.message(message)?.unwrap().seq_start)
        });
        let intent = Intent {
            id: "i".into(),
            message_id: message.into(),
            target_seq: target.await.unwrap(),
            cut,
        };
        agents.close().await;
        drop(agents);
        let storage = Storage::open(&folder.0).unwrap();
        let conversations = &storage.conversations;
        conversations.set_rewind("a", Some(&intent)).unwrap();
        drop(storage);
        Self {
            agents: load(&provider, &folder).await,
            provider,
            folder,
        }
    }
}

const UNSURE: &str = "Paseo could not confirm whether the conversation was rewound. Reload the \
                      agent to check, or fork the chat from an earlier message.";

#[tokio::test]
async fn a_provider_that_does_not_say_what_it_removed_is_asked_for_its_messages() {
    let test = Test::new(&["one", "two", "three"]).await;
    test.rewind("two").await.unwrap();
    assert_eq!(test.said().await, ["one"]);
    assert_eq!(
        test.rewind("three").await.unwrap_err(),
        RewindError::Gone.to_string()
    );
    test.provider.0.lock().unwrap().lies = true;
    assert_eq!(test.say("four").await, None);
    let error = test.rewind("four").await.unwrap_err();
    assert_eq!(error, RewindError::NothingHappened.to_string());
    assert_eq!(test.say("five").await, None);
    assert_eq!(test.said().await, ["one", "four", "five"]);
}

#[tokio::test]
async fn a_rewind_that_the_daemon_did_not_finish_is_finished_before_the_next_message() {
    // The provider said that it went back.
    let test = Test::new(&["one", "two"]).await;
    let test = test.stop_in_rewind("two", Some(Cut::AtTarget)).await;
    assert_eq!(test.say("three").await, None);
    assert_eq!(test.said().await, ["one", "three"]);

    // It went back, but could not say it any more.
    let test = Test::new(&["one", "two"]).await;
    test.provider.0.lock().unwrap().messages.truncate(1);
    let test = test.stop_in_rewind("two", None).await;
    assert_eq!(test.say("three").await, None);
    assert_eq!(test.said().await, ["one", "three"]);

    // It never went back.
    let test = Test::new(&["one", "two"]).await;
    let test = test.stop_in_rewind("two", None).await;
    assert_eq!(test.say("three").await, None);
    assert_eq!(test.said().await, ["one", "two", "three"]);
}

#[tokio::test]
async fn nothing_goes_to_a_provider_that_may_have_gone_back() {
    let test = Test::new(&["one", "two"]).await;
    test.provider.0.lock().unwrap().forgets = true;
    let test = test.stop_in_rewind("two", None).await;
    assert_eq!(test.say("three").await.as_deref(), Some(UNSURE));
    assert_eq!(test.rewind("one").await.unwrap_err(), UNSURE);
    assert_eq!(test.provider.0.lock().unwrap().messages.len(), 2);
}
