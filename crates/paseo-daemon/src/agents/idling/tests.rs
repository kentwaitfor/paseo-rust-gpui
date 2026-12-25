use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use paseo_core::agents::{About, Answer, Catalog, Change, Outcome, Plan, Prompt, Session, Status};
use serde_json::json;
use tokio::sync::{Notify, mpsc};

use super::*;
use crate::adapters::files::TestFolder;
use crate::adapters::storage::Storage;
use crate::agents::When;
use crate::catalogs::{Catalogs, Known};
use crate::providers::{Changed, Event, Handle, Opened, Opening, Provider, What};

/// What a program says when it is asked whether it can stop.
#[derive(Clone, Default)]
enum Says {
    #[default]
    Yes,
    No,
    Nothing,
    Error,
    /// Yes, but only after this.
    After(Arc<Notify>),
}

/// Its conversations have the title of their agent as their id. "nameless" has none.
#[derive(Clone, Default)]
struct Programs(Arc<Mutex<Memory>>);

#[derive(Default)]
struct Memory {
    says: HashMap<String, Says>,
    asked: usize,
    closed: Vec<String>,
    /// See [`Handle::stays_after_end`].
    stays: bool,
}

struct Program(Programs, String, Mutex<Option<mpsc::Sender<Event>>>);

impl Provider for Programs {
    fn about(&self) -> About {
        About::default()
    }

    fn catalog<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
        let (sender, events) = mpsc::channel(8);
        let title = opening.title.unwrap_or_default();
        let session = opening.resume.unwrap_or_else(|| Session {
            id: title.replace("nameless", ""),
            ..Session::default()
        });
        let handle = Arc::new(Program(self.clone(), title, Mutex::new(Some(sender))));
        Box::pin(async {
            Ok(Opened {
                session,
                events,
                handle,
            })
        })
    }
}

impl Program {
    fn sender(&self) -> mpsc::Sender<Event> {
        self.2.lock().unwrap().clone().unwrap()
    }
}

impl Handle for Program {
    /// Works until it is interrupted if it is told "work", and ends with the turn after "end".
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            if prompt.text() == "work" {
                return Ok(());
            }
            let sender = self.sender();
            if prompt.text() == "end" {
                self.2.lock().unwrap().take();
            }
            let what = What::Ended(Outcome::Completed {
                usage: None,
                metrics: vec![],
            });
            let turn = turn.into();
            sender.send(Event { turn, what }).await.unwrap();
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

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let what = What::Ended(Outcome::Canceled {
                reason: "Interrupted".into(),
            });
            let turn = turn.into();
            let sender = self.sender();
            sender.send(Event { turn, what }).await.unwrap();
            Ok(())
        })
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

    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        let says = {
            let mut memory = self.0.0.lock().unwrap();
            memory.asked += 1;
            memory.says.get(&self.1).cloned().unwrap_or_default()
        };
        Box::pin(async move {
            match says {
                Says::Yes => Ok(true),
                Says::No => Ok(false),
                Says::Nothing => std::future::pending().await,
                Says::Error => Err(ProviderError("unclear".into())),
                Says::After(notify) => {
                    notify.notified().await;
                    Ok(true)
                }
            }
        })
    }

    fn stays_after_end(&self) -> bool {
        self.0.0.lock().unwrap().stays
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        self.0.0.lock().unwrap().closed.push(self.1.clone());
        Box::pin(async {})
    }
}

struct Test {
    agents: Agents,
    programs: Programs,
    clocks: Clocks,
    wants: AtomicBool,
    start: Duration,
    _folder: TestFolder,
}

impl Test {
    /// Agents that work for the one before them. The first look at them is at minute 0.
    async fn new(names: &[&str]) -> Self {
        let (programs, folder) = (Programs::default(), TestFolder::new());
        let provider: Arc<dyn Provider> = Arc::new(programs.clone());
        let known = Known::new(IndexMap::from([("programs".to_owned(), provider)]));
        let catalogs = Catalogs::new(known, "/".into(), Arc::default());
        let storage = Storage::open(&folder.0).unwrap();
        let agents = Agents::load(Arc::new(catalogs), storage, Arc::default());
        let mut test = Self {
            agents: agents.await.unwrap(),
            programs,
            clocks: Clocks::default(),
            wants: AtomicBool::new(true),
            start: Duration::ZERO,
            _folder: folder,
        };
        let mut parent = None;
        for name in names {
            let labels = match parent.replace(name) {
                Some(parent) => json!({ "paseo.parent-agent-id": parent }),
                None => json!({}),
            };
            let plan = Plan {
                id: (*name).into(),
                provider: "programs".into(),
                cwd: "/".into(),
                title: Some((*name).into()),
                labels: serde_json::from_value(labels).unwrap(),
                ..Plan::default()
            };
            test.agents.create(plan).await.unwrap();
        }
        test.start = now() + Duration::from_secs(1);
        assert!(test.sweep(0).await.is_empty());
        test
    }

    fn say(&self, name: &str, says: Says) {
        let mut memory = self.programs.0.lock().unwrap();
        memory.says.insert(name.into(), says);
    }

    async fn sweep(&mut self, minute: u64) -> Vec<String> {
        let now = self.start + Duration::from_mins(minute);
        let wants = || self.wants.load(Ordering::Relaxed);
        sweep(&self.agents, &mut self.clocks, now, &wants).await
    }

    async fn sweeps(&mut self, minutes: &[u64]) -> Vec<Vec<String>> {
        let mut all = vec![];
        for minute in minutes {
            all.push(self.sweep(*minute).await);
        }
        all
    }

    async fn status(&self, name: &str) -> Status {
        self.agents.get(name).await.unwrap().status()
    }
}

const NONE: [&str; 0] = [];

#[tokio::test]
async fn an_agent_stops_after_exactly_one_hour_and_goes_on_with_the_next_message() {
    let mut test = Test::new(&["a"]).await;
    assert_eq!(test.sweeps(&[59, 60]).await, [vec![], vec!["a"]]);
    assert_eq!(test.programs.0.lock().unwrap().closed, ["a"]);
    assert_eq!(test.status("a").await, Status::Closed);
    // There is nothing to stop any more.
    assert_eq!(test.sweep(200).await, NONE);

    test.agents.send("a", "hi", None, When::Now).await.unwrap();
    test.agents.finish("a", None).await.unwrap();
    assert_eq!(test.status("a").await, Status::Idle);
}

#[tokio::test]
async fn work_begins_the_hour_again_and_the_provider_is_not_asked() {
    let mut test = Test::new(&["a"]).await;
    let asked = test.programs.0.lock().unwrap().asked;
    let sent = test.agents.send("a", "work", None, When::Now).await;
    sent.unwrap();
    assert_eq!(test.sweep(61).await, NONE);
    assert_eq!(test.programs.0.lock().unwrap().asked, asked);
    test.agents.cancel("a").await.unwrap();
    test.agents.finish("a", None).await.unwrap();
    let all = test.sweeps(&[62, 121, 122]).await;
    assert_eq!(all, [vec![], vec![], vec!["a"]]);
}

#[tokio::test]
async fn a_use_for_the_program_begins_the_hour_again() {
    let mut test = Test::new(&["a"]).await;
    test.say("a", Says::No);
    assert_eq!(test.sweeps(&[61, 119]).await, [NONE, NONE]);
    test.say("a", Says::Yes);
    let all = test.sweeps(&[120, 179, 180]).await;
    assert_eq!(all, [vec![], vec![], vec!["a"]]);
}

#[tokio::test(start_paused = true)]
async fn an_error_only_puts_the_stop_off() {
    let mut test = Test::new(&["a"]).await;
    test.say("a", Says::Error);
    assert_eq!(test.sweeps(&[61, 119]).await, [NONE, NONE]);
    test.say("a", Says::Nothing);
    assert_eq!(test.sweep(120).await, NONE);
    test.say("a", Says::Yes);
    assert_eq!(test.sweep(121).await, ["a"]);
}

#[tokio::test]
async fn an_error_changes_nothing_about_an_earlier_use() {
    let mut test = Test::new(&["a"]).await;
    test.say("a", Says::No);
    test.sweep(61).await;
    test.say("a", Says::Error);
    test.sweep(62).await;
    test.say("a", Says::Yes);
    let all = test.sweeps(&[63, 122, 123]).await;
    assert_eq!(all, [vec![], vec![], vec!["a"]]);
}

#[tokio::test]
async fn a_helper_with_a_use_for_its_program_keeps_its_parent() {
    let mut test = Test::new(&["a", "b"]).await;
    // An error of the one does not hide the use of the other.
    test.say("a", Says::Error);
    test.say("b", Says::No);
    assert_eq!(test.sweep(61).await, NONE);
    test.say("a", Says::Yes);
    test.say("b", Says::Yes);
    let all = test.sweeps(&[62, 121, 122]).await;
    assert_eq!(all, [vec![], vec![], vec!["a", "b"]]);
}

#[tokio::test]
async fn a_helper_that_cannot_come_back_stays_but_keeps_its_parent_only_while_it_works() {
    let mut test = Test::new(&["a", "nameless"]).await;
    let sent = test.agents.send("nameless", "work", None, When::Now).await;
    sent.unwrap();
    assert_eq!(test.sweep(61).await, NONE);
    test.agents.cancel("nameless").await.unwrap();
    test.agents.finish("nameless", None).await.unwrap();
    let all = test.sweeps(&[62, 122]).await;
    assert_eq!(all, [vec![], vec!["a"]]);
    assert_eq!(test.status("nameless").await, Status::Idle);
}

#[tokio::test]
async fn an_agent_that_gets_work_while_its_provider_answers_goes_on() {
    let mut test = Test::new(&["a"]).await;
    let notify = Arc::new(Notify::new());
    test.say("a", Says::After(Arc::clone(&notify)));
    let now = test.start + Duration::from_mins(61);
    let looks = sweep(&test.agents, &mut test.clocks, now, &|| true);
    let works = async {
        while test.programs.0.lock().unwrap().asked < 2 {
            tokio::task::yield_now().await;
        }
        let sent = test.agents.send("a", "work", None, When::Now).await;
        sent.unwrap();
        notify.notify_one();
    };
    let (stopped, ()) = tokio::join!(looks, works);
    assert_eq!(stopped, NONE);
    assert_eq!(test.status("a").await, Status::Running);
}

#[tokio::test]
async fn an_agent_whose_program_ended_closes_unless_its_provider_keeps_those() {
    for (stays, stopped) in [(false, vec!["a"]), (true, vec![])] {
        let mut test = Test::new(&["a"]).await;
        test.programs.0.lock().unwrap().stays = stays;
        test.agents.send("a", "end", None, When::Now).await.unwrap();
        test.agents.finish("a", None).await.unwrap();
        assert_eq!(test.sweeps(&[59, 61, 200]).await.concat(), stopped);
        assert_eq!(test.programs.0.lock().unwrap().closed, NONE);
    }
}

#[tokio::test]
async fn nothing_stops_while_the_user_does_not_want_it() {
    let mut test = Test::new(&["a"]).await;
    let asked = test.programs.0.lock().unwrap().asked;
    test.wants.store(false, Ordering::Relaxed);
    assert_eq!(test.sweep(61).await, NONE);
    assert_eq!(test.programs.0.lock().unwrap().asked, asked);

    // Also if the user changes that during the look. The time counts on.
    let notify = Arc::new(Notify::new());
    test.say("a", Says::After(Arc::clone(&notify)));
    let wants = AtomicBool::new(true);
    let now = test.start + Duration::from_mins(61);
    let is_wanted = || wants.load(Ordering::Relaxed);
    let looks = sweep(&test.agents, &mut test.clocks, now, &is_wanted);
    let refuses = async {
        while test.programs.0.lock().unwrap().asked == asked {
            tokio::task::yield_now().await;
        }
        wants.store(false, Ordering::Relaxed);
        notify.notify_one();
    };
    let (stopped, ()) = tokio::join!(looks, refuses);
    assert_eq!(stopped, NONE);

    test.say("a", Says::Yes);
    test.wants.store(true, Ordering::Relaxed);
    assert_eq!(test.sweep(62).await, ["a"]);
}
