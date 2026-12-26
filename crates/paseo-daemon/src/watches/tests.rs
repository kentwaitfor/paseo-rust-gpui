use std::sync::{Mutex as Shared, MutexGuard};

use futures_util::FutureExt;
use paseo_core::watches::{Activity, ActivityKind, Check, CheckState};
use serde_json::{Value, json};
use tokio::time::sleep;

use super::*;
use crate::adapters::files::TestFolder;

const URL: &str = "https://github.com/owner/repo/pull/42";
const GITLAB: &str = "https://gitlab.com/org/app/-/merge_requests/9";

fn s(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// Code hosts that say what a test wants.
#[derive(Clone, Default)]
struct Hosts(Arc<Shared<Said>>);

#[derive(Default)]
struct Said {
    /// Pull requests that are not here cannot be read.
    now: HashMap<String, Snapshot>,
    /// Every address that was looked at.
    looks: Vec<String>,
    found: Vec<String>,
    is_offline: bool,
    pause: Option<Pause>,
    /// How long an answer takes.
    delay: Duration,
    /// These are not read because the host asks to wait.
    refused: HashSet<String>,
    /// How many looks go on now.
    going: usize,
}

impl Hosts {
    fn said(&self) -> MutexGuard<'_, Said> {
        self.0.lock().unwrap()
    }

    fn say(&self, url: &str, change: impl FnOnce(&mut Snapshot)) {
        let mut snapshot = Snapshot {
            status: Status {
                state: State::Open,
                head_sha: "aaa".into(),
                checks_state: CheckState::Pending,
                checks: vec![],
                review_decision: None,
            },
            activity: vec![],
        };
        change(&mut snapshot);
        self.said().now.insert(url.into(), snapshot);
    }

    fn looks(&self) -> usize {
        self.said().looks.len()
    }
}

impl Sources for Hosts {
    fn find<'a>(&'a self, address: &'a str) -> BoxFuture<'a, Result<Found, String>> {
        let mut said = self.said();
        said.found.push(address.to_owned());
        let kinds = ["github", "gitlab"].into_iter();
        let mut found = kinds.filter_map(|forge| {
            let url = self.url(forge, address)?;
            Some(Found {
                forge: forge.into(),
                url,
            })
        });
        let found = found.next().ok_or("Enter a supported change request URL.");
        let found = match said.is_offline {
            true => Err("Host probe failed".to_owned()),
            false => found.map_err(str::to_owned),
        };
        async { found }.boxed()
    }

    fn can_watch(&self, forge: &str) -> bool {
        matches!(forge, "github" | "gitlab")
    }

    fn url(&self, forge: &str, address: &str) -> Option<String> {
        let word = match forge {
            "github" => "/pull/",
            "gitlab" => "/merge_requests/",
            _ => return None,
        };
        let url = address.contains(word);
        url.then(|| address.trim_end_matches('/').to_owned())
    }

    fn describe(&self, forge: &str, url: &str) -> String {
        format!("{forge} {}", url.rsplit('/').next().unwrap_or_default())
    }

    fn host(&self, forge: &str, _: &str) -> String {
        format!("{forge}.example.com")
    }

    fn pace(&self, forge: &str, _: &str) -> Pace {
        match forge {
            "gitlab" => Pace::Apart(2),
            _ => Pace::Together,
        }
    }

    fn pause(&self, _: &str, _: &str) -> Option<Pause> {
        self.said().pause.clone()
    }

    fn look<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        asked: &'a [AskedRequest],
    ) -> BoxFuture<'a, Vec<Result<Snapshot, Failure>>> {
        async move {
            let delay = self.said().delay;
            self.said().going += 1;
            // Also if nobody waits for it any more.
            let _end = Ending(self);
            sleep(delay).await;
            let mut said = self.said();
            let each = asked.iter().map(|one| {
                said.looks.push(one.url.clone());
                if said.refused.contains(&one.url) {
                    let (host, until) = ("gitlab.example.com".into(), Timestamp::now());
                    return Err(Failure::Busy { host, until });
                }
                let found = said.now.get(&one.url).cloned();
                found.ok_or_else(|| Failure::Useless("Forge unavailable".into()))
            });
            each.collect()
        }
        .boxed()
    }
}

struct Ending<'a>(&'a Hosts);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.0.said().going -= 1;
    }
}

/// Agents that never read their letters.
#[derive(Clone, Default)]
struct Agents(Arc<Shared<Inboxes>>);

#[derive(Default)]
struct Inboxes {
    archived: HashSet<String>,
    letters: Vec<(String, Letter)>,
    /// Those that an agent has already. They do not come again.
    ids: HashSet<String>,
    are_full: bool,
    shown: HashMap<String, Vec<Going>>,
}

impl Agents {
    fn all(&self) -> MutexGuard<'_, Inboxes> {
        self.0.lock().unwrap()
    }

    /// The texts for an agent without their first lines, which are always the same.
    fn news(&self, agent: &str) -> Vec<String> {
        let all = self.all();
        let own = all.letters.iter().filter(|(to, _)| to == agent);
        let news = own.map(|(_, letter)| {
            let (first, rest) = letter.text.split_once('\n').unwrap();
            let Some(Sender::ChangeRequest(url)) = &letter.sender else {
                panic!("not from a pull request");
            };
            assert_eq!(first, format!("Paseo change request update for {url}"));
            rest.to_owned()
        });
        news.collect()
    }

    fn shown(&self, agent: &str) -> Vec<Going> {
        self.all().shown.get(agent).cloned().unwrap_or_default()
    }

    /// The agent gets everything that waits for it.
    fn read(&self) {
        self.all().letters.clear();
    }
}

impl Audience for Agents {
    fn is_active(&self, agent: String) -> BoxFuture<'static, bool> {
        let is_active = !self.all().archived.contains(&agent);
        async move { is_active }.boxed()
    }

    fn send(&self, to: String, letter: Letter) -> BoxFuture<'static, Result<(), String>> {
        let mut all = self.all();
        let sent = match all.are_full {
            true => Err("full".to_owned()),
            false => {
                if all.ids.insert(letter.id.clone()) {
                    all.letters.push((to, letter));
                }
                Ok(())
            }
        };
        async { sent }.boxed()
    }

    fn take_back(
        &self,
        agent: String,
        urls: HashSet<String>,
    ) -> BoxFuture<'static, Option<String>> {
        let mut first = None;
        self.all().letters.retain(|(to, letter)| {
            let Some(Sender::ChangeRequest(url)) = &letter.sender else {
                return true;
            };
            let is_meant = *to == agent && urls.contains(url);
            if is_meant {
                first.get_or_insert_with(|| url.clone());
            }
            !is_meant
        });
        async { first }.boxed()
    }

    fn show(&self, agent: String, all: Vec<Going>) -> BoxFuture<'static, ()> {
        self.all().shown.insert(agent, all);
        async {}.boxed()
    }
}

struct Test {
    home: TestFolder,
    hosts: Hosts,
    agents: Agents,
    watches: Arc<Watches>,
}

impl Test {
    async fn new() -> Self {
        let hosts = Hosts::default();
        hosts.say(URL, |_| {});
        hosts.say(GITLAB, |_| {});
        Self::with(TestFolder::new(), hosts, Agents::default()).await
    }

    async fn with(home: TestFolder, hosts: Hosts, agents: Agents) -> Self {
        let (sources, audience) = (Arc::new(hosts.clone()), Arc::new(agents.clone()));
        let watches = Watches::start(&home.0, sources, audience).await;
        Self {
            home,
            hosts,
            agents,
            watches,
        }
    }

    /// Starts with this in the file.
    async fn saved(saved: Value, change: impl FnOnce(&Hosts, &Agents)) -> Self {
        let home = TestFolder::new();
        std::fs::write(file(&home), saved.to_string()).unwrap();
        let (hosts, agents) = (Hosts::default(), Agents::default());
        hosts.say(URL, |_| {});
        change(&hosts, &agents);
        Self::with(home, hosts, agents).await
    }

    async fn restarted(self) -> Self {
        self.watches.close().await;
        Self::with(self.home, self.hosts, self.agents).await
    }

    /// Another daemon that finds what this one has saved until now, as after a crash. Nothing that this one does later
    /// matters for it.
    async fn after_a_crash(&self, change: impl FnOnce(&Agents)) -> Self {
        let agents = Agents::default();
        {
            let (before, mut after) = (self.agents.all(), agents.all());
            after.ids.clone_from(&before.ids);
            after.archived.clone_from(&before.archived);
        }
        change(&agents);
        let home = TestFolder::new();
        std::fs::copy(file(&self.home), file(&home)).unwrap();
        Self::with(home, self.hosts.clone(), agents).await
    }

    fn read(&self) -> Value {
        serde_json::from_slice(&std::fs::read(file(&self.home)).unwrap()).unwrap()
    }

    async fn watch(&self, agent: &str) -> Begun {
        self.watches.watch(agent, URL).await.unwrap()
    }
}

fn file(home: &TestFolder) -> PathBuf {
    home.0.join("change-request-watches.json")
}

fn comment(id: &str) -> Activity {
    Activity {
        id: id.into(),
        kind: ActivityKind::Comment,
        url: format!("{URL}#{id}"),
        updated_at: Some("2026-11-27T10:00:00Z".into()),
        message: None,
    }
}

/// As Paseo saves it.
fn saved(url: &str, agents: &[&str], events: &[(&str, &str)]) -> Value {
    let watchers = agents
        .iter()
        .map(|agent| json!({ "agentId": agent, "startedAt": "2026-01-01" }));
    let recipients = events
        .iter()
        .map(|(agent, event)| json!({ "agentId": agent, "events": [event] }));
    let mut saved = json!({
        "forge": "github",
        "url": url,
        "snapshot": {
            "state": "open",
            "headSha": "aaa",
            "checksState": "pending",
            "checks": [],
            "reviewDecision": null,
        },
        "seenActivity": [],
        "activityUpdatedAt": {},
        "watchers": watchers.collect::<Vec<_>>(),
    });
    if !events.is_empty() {
        let recipients: Vec<_> = recipients.collect();
        saved["pendingDigest"] = json!({ "id": "digest-1", "recipients": recipients });
    }
    saved
}

#[tokio::test(start_paused = true)]
async fn agents_share_the_looks_at_a_pull_request() {
    let test = Test::new().await;
    let first = test.watch("first").await;
    assert!(first.subscribed && !first.stale);
    assert_eq!((&*first.url, &*first.status.head_sha), (URL, "aaa"));
    let shown = serde_json::to_value(&first).unwrap();
    assert_eq!(
        (&shown["state"], &shown["headSha"]),
        (&"open".into(), &"aaa".into())
    );
    assert_eq!(test.watch("second").await, first);
    assert_eq!(test.hosts.looks(), 1);

    let list = test.agents.shown("first");
    assert_eq!(list.len(), 1);
    let work = &list[0].work;
    assert_eq!(Watch::url_in(&work.id), Some(URL));
    assert_eq!(work.description.as_deref(), Some("github 42"));
    assert_eq!((&*work.kind, work.can_stop), ("monitor", true));
    let second = test.agents.shown("second");
    assert_eq!(second[0].work, *work);
    assert_ne!(second[0].stop, list[0].stop);
    // Doing it again changes nothing.
    test.watch("first").await;
    assert_eq!(test.agents.shown("first"), list);

    // The next looks are at 20 and 35 seconds: 15 later, on a multiple of 5.
    sleep(s(19)).await;
    assert_eq!(test.hosts.looks(), 1);
    sleep(s(2)).await;
    assert_eq!(test.hosts.looks(), 2);
    sleep(s(15)).await;
    assert_eq!(test.hosts.looks(), 3);
}

/// Agents that watch merge requests with these numbers. Nobody looked at them yet.
async fn merge_requests(
    numbers: std::ops::RangeInclusive<u8>,
    delay: Duration,
) -> (Test, Vec<String>) {
    let urls: Vec<_> = numbers.map(|at| format!("{GITLAB}{at}")).collect();
    let saved = urls.iter().map(|url| {
        let mut saved = saved(url, &["first"], &[]);
        saved["forge"] = "gitlab".into();
        saved
    });
    let test = Test::saved(saved.collect(), |hosts, _| {
        for url in &urls {
            hosts.say(url, |_| {});
        }
        hosts.said().delay = delay;
    });
    (test.await, urls)
}

#[tokio::test(start_paused = true)]
async fn merge_requests_on_a_host_take_turns() {
    let (test, urls) = merge_requests(1..=3, s(4)).await;
    let looked = |at: &[usize]| {
        let all: Vec<_> = at.iter().map(|at| urls[*at].clone()).collect();
        assert_eq!(test.hosts.said().looks, all);
    };
    sleep(s(1)).await;
    assert_eq!(test.hosts.said().going, 2);
    sleep(s(4)).await;
    looked(&[0, 1]);
    assert_eq!(test.hosts.said().going, 1);
    sleep(s(4)).await;
    looked(&[0, 1, 2]);

    // The next look is 20 seconds after the end of the last one, whatever the others do.
    sleep(s(14)).await;
    assert_eq!(test.hosts.said().going, 0);
    sleep(s(2)).await;
    assert_eq!(test.hosts.said().going, 2);
    sleep(s(4)).await;
    looked(&[0, 1, 2, 0, 1]);
}

#[tokio::test(start_paused = true)]
async fn a_merge_request_that_cannot_be_read_is_looked_at_less_often() {
    let (test, urls) = merge_requests(1..=1, s(0)).await;
    let snapshot = test.hosts.said().now.remove(&urls[0]).unwrap();
    // After 20, 40, 80 and 160 seconds, and then every 300.
    let mut count = 0;
    sleep(s(1)).await;
    for wait in [20, 40, 80, 160, 300, 300] {
        count += 1;
        assert_eq!(test.hosts.looks(), count);
        sleep(s(wait - 1)).await;
        assert_eq!(test.hosts.looks(), count, "{wait}");
        sleep(s(1)).await;
    }
    test.hosts.said().now.insert(urls[0].clone(), snapshot);
    sleep(s(300)).await;
    // From then on every 20 seconds again.
    let count = test.hosts.looks();
    sleep(s(60)).await;
    assert_eq!(test.hosts.looks(), count + 3);

    // It is no failure if the host asks to wait.
    test.hosts.said().refused.insert(urls[0].clone());
    sleep(s(60)).await;
    assert_eq!(test.hosts.looks(), count + 6);
}

#[tokio::test(start_paused = true)]
async fn a_look_ends_when_nobody_watches_the_merge_request_any_more() {
    let (test, urls) = merge_requests(1..=3, s(60)).await;
    sleep(s(1)).await;
    assert_eq!(test.hosts.said().going, 2);
    test.watches.unwatch("first", &urls[0]).await.unwrap();
    test.watches.unwatch("first", &urls[2]).await.unwrap();
    sleep(s(1)).await;
    assert_eq!(test.hosts.said().going, 1);
    test.watches.close().await;
    sleep(s(1)).await;
    assert_eq!(test.hosts.said().going, 0);
    assert_eq!(test.hosts.looks(), 0);
}

#[tokio::test(start_paused = true)]
async fn only_the_token_of_this_watch_stops_it() {
    let test = Test::new().await;
    test.watch("first").await;
    test.watch("second").await;
    let token = || test.agents.shown("first")[0].stop.clone().unwrap();
    let old = token();
    let removed = test.watches.unwatch("first", URL).await;
    assert_eq!(removed, Ok((URL.into(), true)));
    test.watch("first").await;
    assert_eq!(
        test.watches.stop("first", URL, &old).await,
        Err(OVER.into())
    );
    let others = test.agents.shown("second")[0].stop.clone().unwrap();
    let wrong = test.watches.stop("first", URL, &others).await;
    assert_eq!(wrong, Err(OVER.into()));
    test.watches.stop("first", URL, &token()).await.unwrap();
    assert_eq!(test.agents.shown("first"), []);
    assert_eq!(test.agents.shown("second").len(), 1);

    test.watches.forget("second").await;
    assert_eq!(test.agents.shown("second"), []);
    assert_eq!(test.read(), json!([]));
    let looks = test.hosts.looks();
    sleep(s(60)).await;
    assert_eq!(test.hosts.looks(), looks);
    let removed = test.watches.unwatch("second", URL).await;
    assert_eq!(removed, Ok((URL.into(), false)));
}

#[tokio::test(start_paused = true)]
async fn news_of_half_a_minute_is_one_letter() {
    let test = Test::new().await;
    test.watch("first").await;
    let check = Check {
        id: "1".into(),
        name: "build".into(),
        state: CheckState::Failed,
        url: Some("https://ci.example/1".into()),
    };
    let failed = |snapshot: &mut Snapshot| {
        snapshot.status.checks_state = CheckState::Failed;
        snapshot.status.checks = vec![check.clone()];
    };
    test.hosts.say(URL, failed);
    // The look at 20 s hears of it, so the letter goes at 50 s.
    sleep(s(25)).await;
    let second = test.watch("second").await;
    assert_eq!(second.status.checks, std::slice::from_ref(&check));
    test.hosts.say(URL, |snapshot| {
        failed(snapshot);
        snapshot.activity = vec![comment("one")];
    });
    sleep(s(24)).await;
    assert!(test.agents.all().letters.is_empty());
    sleep(s(2)).await;
    let told = r#"Check failed on aaa: "build" (https://ci.example/1)"#;
    let new = format!("New comment: {URL}#one");
    assert_eq!(test.agents.news("first"), [format!("{told}\n{new}")]);
    assert_eq!(test.agents.news("second"), [new]);
    sleep(s(100)).await;
    assert_eq!(test.agents.all().letters.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn news_can_be_taken_back_until_an_agent_reads_it() {
    // At 25 s, the news is not sent yet. At 60 s, it waits in the queues.
    for later in [25, 60] {
        let test = Test::new().await;
        test.watch("first").await;
        test.watch("second").await;
        test.hosts
            .say(URL, |snapshot| snapshot.status.state = State::Merged);
        sleep(s(later)).await;
        // The end is known, so nobody looks any more, and nobody waits.
        assert_eq!(test.hosts.looks(), 2);
        assert_eq!(test.agents.shown("first"), []);
        test.hosts.said().is_offline = true;
        let found = test.hosts.said().found.len();
        let removed = test.watches.unwatch("first", &format!("{URL}/")).await;
        assert_eq!(removed, Ok((URL.into(), true)));
        assert_eq!(test.hosts.said().found.len(), found);
        sleep(s(60)).await;
        assert_eq!(test.agents.news("first"), [""; 0]);
        assert_eq!(test.agents.news("second"), ["Change request merged."]);
        test.agents.read();
        // Now only the host could tell how the address is really written.
        let failed = test.watches.unwatch("second", URL).await;
        assert_eq!(failed, Err("Host probe failed".into()));
        test.hosts.said().is_offline = false;
        let removed = test.watches.unwatch("second", URL).await;
        assert_eq!(removed, Ok((URL.into(), false)));
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_known_goes_from_one_agent_to_the_next() {
    let test = Test::new().await;
    test.watch("first").await;
    test.hosts
        .say(URL, |snapshot| snapshot.status.head_sha = "new".into());
    sleep(s(21)).await;
    let (joined, removed) = tokio::join!(
        test.watches.watch("second", URL),
        test.watches.unwatch("first", URL),
    );
    assert_eq!(joined.unwrap().status.head_sha, "new");
    assert_eq!(removed, Ok((URL.into(), true)));
    assert_eq!(test.hosts.looks(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_closed_pull_request_is_only_told() {
    let test = Test::new().await;
    test.hosts
        .say(URL, |snapshot| snapshot.status.state = State::Closed);
    let begun = test.watch("first").await;
    assert!(!begun.subscribed);
    assert_eq!(begun.status.state, State::Closed);
    assert_eq!(test.agents.shown("first"), []);
    sleep(s(60)).await;
    assert_eq!(test.hosts.looks(), 1);
}

#[tokio::test(start_paused = true)]
async fn nobody_watches_what_cannot_be_read() {
    let test = Test::new().await;
    test.hosts.said().now.clear();
    let (first, second) = tokio::join!(
        test.watches.watch("first", URL),
        test.watches.watch("second", URL),
    );
    assert_eq!(first, Err("Forge unavailable".into()));
    assert_eq!(second, first);
    assert_eq!(test.hosts.looks(), 1);
    let refused = test.watches.watch("first", "https://example.com").await;
    assert_eq!(refused, Err("Enter a supported change request URL.".into()));

    test.hosts.say(URL, |_| {});
    test.hosts.said().pause = Some(Pause {
        until: Timestamp::now() + s(3600),
        why: "paused".into(),
    });
    assert_eq!(test.watches.watch("first", URL).await, Err("paused".into()));
    test.hosts.said().pause = None;
    test.agents.all().archived.insert("first".into());
    let gone = Err("Agent is no longer active".into());
    assert_eq!(test.watches.watch("first", URL).await, gone);
    sleep(s(60)).await;
    assert_eq!(test.hosts.looks(), 2);

    // An agent that goes while the host is asked gets nothing, and neither does one of a daemon that ends.
    test.hosts.said().delay = s(5);
    let watch = |agent: &'static str| {
        let watches = Arc::clone(&test.watches);
        tokio::spawn(async move { watches.watch(agent, URL).await })
    };
    let second = watch("second");
    sleep(s(1)).await;
    test.watches.close().await;
    let ended = Err("Change request observation ended".into());
    assert_eq!(second.await.unwrap(), ended);
    let closed = Err("Change request watches are closed".into());
    assert_eq!(test.watches.watch("second", URL).await, closed);
}

#[tokio::test(start_paused = true)]
async fn an_unreadable_pull_request_stays_watched() {
    let test = Test::new().await;
    test.watch("first").await;
    test.hosts.said().now.clear();
    sleep(s(21)).await;
    let second = test.watch("second").await;
    assert!(second.stale && second.subscribed);
    test.hosts.say(URL, |snapshot| {
        snapshot.status.checks_state = CheckState::Passed;
    });
    sleep(s(15)).await;
    assert!(!test.watch("second").await.stale);
    sleep(s(30)).await;
    assert_eq!(test.agents.news("first"), ["Checks passed on aaa."]);
}

#[tokio::test(start_paused = true)]
async fn a_daemon_that_ends_sends_everything_and_the_next_one_goes_on() {
    let test = Test::new().await;
    test.watch("first").await;
    let before = test.agents.shown("first");
    test.hosts.say(URL, |snapshot| {
        snapshot.status.head_sha = "new".into();
        snapshot.status.checks_state = CheckState::Passed;
    });
    sleep(s(21)).await;
    assert!(test.agents.all().letters.is_empty());
    test.watches.close().await;
    assert_eq!(test.agents.news("first"), ["Checks passed on new."]);

    test.hosts.said().now.clear();
    let test = Test::with(test.home, test.hosts, test.agents).await;
    let after = test.agents.shown("first");
    assert_eq!(
        (&after[0].work, &after[0].since),
        (&before[0].work, &before[0].since)
    );
    assert_ne!(after[0].stop, before[0].stop);
    let begun = test.watch("first").await;
    assert!(begun.stale && begun.subscribed);
    assert_eq!(begun.status.head_sha, "new");
    sleep(s(60)).await;
    assert_eq!(test.agents.all().letters.len(), 1);

    // The last news is about the end, so nothing is left for the next one.
    test.hosts
        .say(URL, |snapshot| snapshot.status.state = State::Merged);
    test.agents.read();
    sleep(s(16)).await;
    let test = test.restarted().await;
    assert_eq!(test.agents.news("first"), ["Change request merged."]);
    assert_eq!(test.read(), json!([]));
    sleep(s(60)).await;
    assert_eq!(test.agents.all().letters.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn news_survives_a_crash_once() {
    let test = Test::new().await;
    for agent in ["withdrawn", "archived", "active"] {
        test.watch(agent).await;
    }
    test.watches.watch("other", GITLAB).await.unwrap();
    test.hosts
        .say(URL, |snapshot| snapshot.status.state = State::Merged);
    test.hosts.say(GITLAB, |snapshot| {
        snapshot.status.checks_state = CheckState::Passed;
    });
    sleep(s(21)).await;
    test.watches.unwatch("withdrawn", URL).await.unwrap();

    let after = test
        .after_a_crash(|agents| agents.all().archived.extend(["archived".into()]))
        .await;
    assert_eq!(after.agents.news("active"), ["Change request merged."]);
    assert_eq!(after.agents.news("other"), ["Checks passed on aaa."]);
    assert_eq!(after.agents.all().letters.len(), 2);
    let left = after.read();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(
        (&left[0]["url"], &left[0]["forge"]),
        (&GITLAB.into(), &"gitlab".into())
    );
    assert_eq!(left[0].get("pendingDigest"), None);

    // The daemon sent it, but ended before it wrote that down.
    let old = std::fs::read(file(&test.home)).unwrap();
    sleep(s(35)).await;
    assert_eq!(test.agents.all().letters.len(), 3);
    std::fs::write(file(&test.home), old).unwrap();
    let again = test.after_a_crash(|_| {}).await;
    assert!(again.agents.all().letters.is_empty());
    sleep(s(60)).await;
    assert!(again.agents.all().letters.is_empty());
}

#[tokio::test(start_paused = true)]
async fn news_of_the_end_stays_when_the_pull_request_opens_again() {
    let test = Test::new().await;
    test.watch("a").await;
    test.hosts
        .say(URL, |snapshot| snapshot.status.state = State::Closed);
    sleep(s(21)).await;
    assert_eq!(test.agents.shown("a"), []);
    test.hosts.say(URL, |_| {});
    test.watch("b").await;
    test.watches.unwatch("b", URL).await.unwrap();
    let after = test.after_a_crash(|_| {}).await;
    assert_eq!(after.agents.news("a"), ["Change request closed."]);
    assert_eq!(after.agents.news("b"), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn nothing_counts_before_it_is_saved() {
    let test = Test::new().await;
    test.watch("first").await;
    test.hosts
        .say(URL, |snapshot| snapshot.status.state = State::Closed);
    sleep(s(21)).await;
    // Nobody can write the file while there is a folder in its place.
    let (path, aside) = (file(&test.home), test.home.0.join("aside"));
    let block = || {
        std::fs::rename(&path, &aside).unwrap();
        std::fs::create_dir(&path).unwrap();
    };
    let unblock = || {
        std::fs::remove_dir(&path).unwrap();
        std::fs::rename(&aside, &path).unwrap();
    };
    block();
    sleep(s(35)).await;
    assert_eq!(test.agents.news("first"), ["Change request closed."]);
    // The file still has the news, so taking back only the letter would bring it again later.
    assert!(test.watches.unwatch("first", URL).await.is_err());
    assert_eq!(test.agents.all().letters.len(), 1);
    test.hosts.say(URL, |_| {});
    assert!(test.watches.watch("second", URL).await.is_err());
    assert_eq!(test.agents.shown("second"), []);

    unblock();
    let removed = test.watches.unwatch("first", URL).await;
    assert_eq!(removed, Ok((URL.into(), true)));
    assert_eq!(test.read(), json!([]));
    let after = test.after_a_crash(|_| {}).await;
    assert!(after.agents.all().letters.is_empty());
}

#[tokio::test(start_paused = true)]
async fn letters_that_did_not_arrive_are_sent_again() {
    let unknown = "https://future.example.com/team/repo/cr/5";
    let news = [("agent", "Checks passed on aaa.")];
    let mut future = saved(unknown, &["agent"], &news);
    future["forge"] = "futureforge".into();
    let test = Test::saved(json!([future]), |_, agents| agents.all().are_full = true).await;
    // Nobody can look at it here, but it stays for a daemon that can.
    assert_eq!(test.agents.shown("agent"), []);
    assert_eq!(test.read()[0]["pendingDigest"]["id"], "digest-1");
    sleep(s(20)).await;
    test.agents.all().are_full = false;
    sleep(s(11)).await;
    assert_eq!(test.agents.news("agent"), ["Checks passed on aaa."]);
    let id = test.agents.all().letters[0].1.id.clone();
    assert_eq!(id, "change-request-digest:digest-1:agent");
    future.as_object_mut().unwrap().remove("pendingDigest");
    assert_eq!(test.read(), json!([future]));
    assert_eq!(test.hosts.looks(), 0);

    // It also stays if that fails while the daemon ends.
    let test = Test::new().await;
    test.watch("first").await;
    test.hosts.say(URL, |snapshot| {
        snapshot.status.checks_state = CheckState::Passed;
    });
    sleep(s(21)).await;
    test.agents.all().are_full = true;
    test.watches.close().await;
    test.agents.all().are_full = false;
    let test = Test::with(test.home, test.hosts, test.agents).await;
    assert_eq!(test.agents.news("first"), ["Checks passed on aaa."]);
}

#[tokio::test(start_paused = true)]
async fn a_file_of_an_older_paseo_is_understood_without_asking() {
    let mut github = saved(URL, &["one", "archived"], &[]);
    let mut gitlab = saved(GITLAB, &["two"], &[]);
    for one in [&mut github, &mut gitlab] {
        one["watchers"][0]
            .as_object_mut()
            .unwrap()
            .remove("startedAt");
        let one = one.as_object_mut().unwrap();
        one.remove("forge");
        one.remove("activityUpdatedAt");
    }
    let test = Test::saved(json!([github, gitlab]), |hosts, agents| {
        hosts.said().is_offline = true;
        agents.all().archived.insert("archived".into());
    })
    .await;
    let described = |agent: &str| test.agents.shown(agent)[0].work.description.clone();
    assert_eq!(described("one").as_deref(), Some("github 42"));
    assert_eq!(described("two").as_deref(), Some("gitlab 9"));
    assert_eq!(test.agents.shown("archived"), []);
    let removed = test.watches.unwatch("one", &format!("{URL}/")).await;
    assert_eq!(removed, Ok((URL.into(), true)));
    assert!(test.hosts.said().found.is_empty());
    let left = test.read();
    assert_eq!(left.as_array().unwrap().len(), 1);
    assert_eq!(
        (&left[0]["url"], &left[0]["forge"]),
        (&GITLAB.into(), &"gitlab".into())
    );
}

#[tokio::test(start_paused = true)]
async fn a_damaged_file_stays_as_it_is() {
    let test = Test::saved(json!({ "not": "a list" }), |_, _| {}).await;
    let failed = Err("Change request watches could not recover.".into());
    assert_eq!(test.watches.watch("first", URL).await, failed);
    test.watches.close().await;
    assert_eq!(test.read(), json!({ "not": "a list" }));
}

#[tokio::test(start_paused = true)]
async fn an_edit_is_told_once_also_after_a_restart() {
    let test = Test::new().await;
    test.watch("owner").await;
    let edited = |at: &'static str| {
        move |snapshot: &mut Snapshot| {
            snapshot.activity = vec![Activity {
                updated_at: Some(format!("2026-11-27T{at}:00:00Z")),
                ..comment("summary")
            }];
        }
    };
    test.hosts.say(URL, edited("10"));
    sleep(s(51)).await;
    assert_eq!(test.agents.news("owner").len(), 1);
    test.agents.read();
    test.hosts.say(URL, edited("11"));
    sleep(s(60)).await;
    let updated = format!("Updated comment: {URL}#summary");
    assert_eq!(test.agents.news("owner"), std::slice::from_ref(&updated));
    test.agents.read();

    let test = test.restarted().await;
    for at in ["11", "10", "11"] {
        test.hosts.say(URL, edited(at));
        sleep(s(20)).await;
    }
    sleep(s(35)).await;
    assert_eq!(test.agents.news("owner"), [""; 0]);
    test.hosts.say(URL, edited("12"));
    sleep(s(60)).await;
    assert_eq!(test.agents.news("owner"), [updated]);
}
