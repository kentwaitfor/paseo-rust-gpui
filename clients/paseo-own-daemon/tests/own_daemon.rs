//! On a made-up computer. Nothing here reads a real folder or sends a signal.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use paseo_own_daemon::{
    Address, Instance, Launcher, Lock, Machine, NotStarted, NotStopped, OwnDaemon, Pid, Ready,
    Stopped, Unreadable, running,
};
use serde_json::{Value, json};

const APP: i32 = 50;
const OURS: i32 = 100;
const THEIRS: i32 = 200;

type Then = Box<dyn FnOnce(&mut Computer)>;
type Event = (Duration, Then);

struct Computer {
    lock: Option<String>,
    running: BTreeSet<i32>,
    signals: Vec<i32>,
    boot_id: Option<String>,
    uptime: Duration,
    /// How long a daemon needs to end after the signal. `None` if it never does.
    ends_after: Option<Duration>,
    later: Vec<Event>,
    /// What happens after the app launches the daemon.
    on_launch: Option<Then>,
    ended: Option<String>,
    killed: Vec<i32>,
}

impl Computer {
    fn new() -> Self {
        Self {
            lock: None,
            running: BTreeSet::from([1, APP]),
            signals: Vec::new(),
            boot_id: None,
            uptime: Duration::from_secs(3600),
            ends_after: Some(Duration::from_secs(1)),
            later: Vec::new(),
            on_launch: None,
            ended: None,
            killed: Vec::new(),
        }
    }

    fn start(&mut self, pid: i32) {
        self.running.insert(pid);
        self.lock = Some(file(pid).to_string());
    }

    fn after(&mut self, time: Duration, then: impl FnOnce(&mut Self) + 'static) {
        self.later.push((self.uptime + time, Box::new(then)));
    }

    fn lock(&self) -> Lock {
        Lock::parse(self.lock.as_ref().unwrap()).unwrap()
    }
}

impl Machine for Computer {
    fn read_lock(&self) -> Result<Option<String>, Unreadable> {
        Ok(self.lock.clone())
    }

    fn remove_lock(&mut self, of: &Instance) {
        if self.lock.is_some() && self.lock().instance == *of {
            self.lock = None;
        }
    }

    fn exists(&self, pid: Pid) -> bool {
        self.running.contains(&pid.number())
    }

    fn ask_to_end(&mut self, pid: Pid) -> Result<(), String> {
        let pid = pid.number();
        self.signals.push(pid);
        if let Some(time) = self.ends_after {
            self.after(time, move |computer| {
                computer.running.remove(&pid);
            });
        }
        Ok(())
    }

    fn own_pid(&self) -> Pid {
        Pid::new(APP).unwrap()
    }

    fn boot_id(&self) -> Option<String> {
        self.boot_id.clone()
    }

    fn booted_at(&self) -> Timestamp {
        "2026-01-02T00:00:00Z".parse().unwrap()
    }

    fn uptime(&self) -> Duration {
        self.uptime
    }

    fn wait(&mut self, time: Duration) {
        self.uptime += time;
        let (now, later) = std::mem::take(&mut self.later)
            .into_iter()
            .partition(|(at, _)| *at <= self.uptime);
        self.later = later;
        for (_, happen) in now {
            happen(self);
        }
    }
}

impl Launcher for Computer {
    fn launch(&mut self) -> Result<Pid, String> {
        let then = self.on_launch.take().expect("the app launches nothing");
        self.running.insert(OURS);
        then(self);
        Ok(Pid::new(OURS).unwrap())
    }

    fn ended(&mut self, child: Pid) -> Option<String> {
        assert_eq!(child.number(), OURS);
        let is_running = self.running.contains(&OURS);
        (!is_running).then(|| self.ended.clone().unwrap_or("exit 0".into()))
    }

    fn kill(&mut self, child: Pid) {
        self.killed.push(child.number());
        self.running.remove(&child.number());
    }

    fn log(&self) -> (PathBuf, String) {
        ("/h/daemon.log".into(), "last line".into())
    }
}

/// `file` on the way: the daemon has the folder and can't be reached yet.
fn unready(pid: i32) -> String {
    let mut file = file(pid);
    file["listen"] = Value::Null;
    file.to_string()
}

/// The daemon has the folder after a second, and can be reached at this time.
fn launching(ready: Option<Duration>) -> Computer {
    let mut computer = Computer::new();
    computer.on_launch = Some(Box::new(move |computer| {
        computer.after(Duration::from_secs(1), |computer| {
            computer.lock = Some(unready(OURS));
        });
        if let Some(ready) = ready {
            computer.after(ready, |computer| {
                let mut file = file(OURS);
                file["serverId"] = json!("srv");
                file["ownerEndpoint"] = json!("/h/owner.sock");
                computer.lock = Some(file.to_string());
            });
        }
    }));
    computer
}

fn at_socket() -> Ready {
    Ready {
        server_id: "srv".into(),
        host_name: "h".into(),
        address: Address::Owner("/h/owner.sock".into()),
    }
}

#[test]
fn the_app_starts_a_daemon_and_waits_for_it() {
    for seconds in [2, 29, 40, 149] {
        let mut computer = launching(Some(Duration::from_secs(seconds)));
        let (own, before) = (OwnDaemon::default(), computer.uptime);
        assert_eq!(own.start(&mut computer), Ok(at_socket()), "{seconds}");
        let took = (computer.uptime - before).as_secs();
        assert!((seconds..seconds + 2).contains(&took), "{took}");
        assert!(own.owns(&computer.lock()));
        // Another start finds it.
        assert_eq!(own.start(&mut computer), Ok(at_socket()));
        assert_eq!(own.stop(&mut computer), Ok(Stopped::Ended));
    }
}

#[test]
fn a_daemon_that_never_gets_ready_goes_on_and_is_still_the_apps() {
    let mut computer = launching(None);
    let (own, before) = (OwnDaemon::default(), computer.uptime);
    assert_eq!(own.start(&mut computer), Err(NotStarted::StillStarting));
    assert_eq!((computer.uptime - before).as_secs(), 150);
    assert!(computer.signals.is_empty() && own.owns(&computer.lock()));
}

#[test]
fn a_quit_while_it_starts_stops_it() {
    let mut computer = launching(None);
    let own = OwnDaemon::default();
    let quits = own.clone();
    computer.after(Duration::from_secs(5), move |computer| {
        assert_eq!(quits.stop(computer), Ok(Stopped::Ended));
    });
    assert!(own.start(&mut computer).is_err());
    assert_eq!(computer.signals, [OURS]);
}

#[test]
fn a_running_daemon_is_used_and_stays_whose_it_is() {
    let (mut computer, own) = (Computer::new(), OwnDaemon::default());
    let mut file = file(THEIRS);
    file["serverId"] = json!("theirs");
    computer.start(THEIRS);
    computer.lock = Some(file.to_string());
    let ready = own.start(&mut computer).unwrap();
    assert_eq!(ready.address, Address::Listen("127.0.0.1:1".into()));
    assert_eq!(own.stop(&mut computer), Ok(Stopped::NotOurs));

    // It got the folder after the app had looked. The app's own then ends by itself.
    let mut computer = Computer::new();
    computer.on_launch = Some(Box::new(move |computer| {
        computer.start(THEIRS);
        computer.lock = Some(file.to_string());
    }));
    assert_eq!(own.start(&mut computer).unwrap().server_id, "theirs");
    assert_eq!(own.stop(&mut computer), Ok(Stopped::NotOurs));
    assert_eq!(computer.signals, [0; 0]);
}

#[test]
fn a_failure_shows_the_end_of_the_log() {
    let mut computer = Computer::new();
    computer.ended = Some("exit 1".into());
    computer.on_launch = Some(Box::new(|computer| {
        computer.after(Duration::from_secs(1), |computer| {
            computer.running.remove(&OURS);
        });
    }));
    let failure = OwnDaemon::default().start(&mut computer).unwrap_err();
    assert_eq!(
        failure.to_string(),
        "Daemon failed to start (exit 1). Logs: /h/daemon.log\nlast line"
    );
    assert!(computer.signals.is_empty() && computer.killed.is_empty());
}

#[test]
fn a_daemon_without_a_readable_file_does_not_stay() {
    for (ends_after, killed) in [(Some(Duration::from_secs(1)), vec![]), (None, vec![OURS])] {
        let mut computer = Computer::new();
        computer.ends_after = ends_after;
        computer.on_launch = Some(Box::new(|computer| computer.lock = Some("{".into())));
        let failure = OwnDaemon::default().start(&mut computer);
        assert_eq!(failure, Err(NotStarted::Unreadable));
        assert_eq!((computer.signals, computer.killed), (vec![OURS], killed));
    }
}

#[test]
fn a_daemon_has_to_say_who_and_where_it_is() {
    let start = |name: &str, value: Value| {
        let mut computer = Computer::new();
        computer.start(THEIRS);
        let mut file = file(THEIRS);
        file["serverId"] = json!("srv");
        file[name] = value;
        computer.lock = Some(file.to_string());
        OwnDaemon::default().start(&mut computer).unwrap_err()
    };
    assert_eq!(start("serverId", json!(" ")), NotStarted::NoServerId);
    assert_eq!(start("serverId", Value::Null), NotStarted::NoServerId);
    assert_eq!(start("listen", json!("")), NotStarted::NoAddress);
}

fn file(pid: i32) -> Value {
    json!({
        "pid": pid, "startedAt": "2026-01-02T00:10:00.000Z", "hostname": "h", "uid": 501,
        "listen": "127.0.0.1:1", "heartbeat": true, "desktopManaged": true,
    })
}

/// A computer where the app has started its daemon.
fn started() -> (Computer, OwnDaemon) {
    let (mut computer, own) = (Computer::new(), OwnDaemon::default());
    computer.start(OURS);
    assert!(own.started(Pid::new(OURS).unwrap(), &computer.lock()));
    (computer, own)
}

#[test]
fn the_app_stops_the_daemon_that_it_started() {
    let (mut computer, own) = started();
    assert_eq!(own.stop(&mut computer), Ok(Stopped::Ended));
    assert_eq!(
        (computer.signals.as_slice(), &computer.lock),
        (&[OURS][..], &None)
    );
    // The number can belong to another program now.
    computer.start(OURS);
    computer.lock = Some(file(OURS).to_string().replace("00:10", "00:20"));
    assert_eq!(own.stop(&mut computer), Ok(Stopped::NotOurs));
    assert_eq!(computer.signals, [OURS]);
}

#[test]
fn a_daemon_of_somebody_else_never_gets_a_signal() {
    // It says that a desktop app started it. That can have been another app.
    let (mut computer, own) = (Computer::new(), OwnDaemon::default());
    computer.start(THEIRS);
    assert!(!own.started(Pid::new(OURS).unwrap(), &computer.lock()));
    assert_eq!(own.stop(&mut computer), Ok(Stopped::NotOurs));

    // Theirs took the folder after ours was gone.
    let (mut computer, own) = started();
    computer.running.remove(&OURS);
    computer.start(THEIRS);
    assert_eq!(own.stop(&mut computer), Ok(Stopped::NotOurs));
    assert_eq!(computer.signals, [0; 0]);
    assert!(computer.lock.is_some());
}

#[test]
fn a_daemon_of_somebody_else_can_end_by_itself() {
    let (mut computer, own) = (Computer::new(), OwnDaemon::default());
    computer.start(THEIRS);
    let theirs = computer.lock().instance;
    computer.running.remove(&THEIRS);
    assert_eq!(running(&mut computer), Ok(None));
    assert_eq!(own.stop(&mut computer), Ok(Stopped::WasNotRunning));
    assert_eq!(
        own.stop_confirmed(&theirs, &mut computer),
        Err(NotStopped::Changed)
    );
    // Its file stays for the next daemon, which knows what to do with it.
    assert!(computer.lock.is_some());
    assert_eq!(computer.signals, [0; 0]);
}

#[test]
fn only_the_confirmed_daemon_is_stopped() {
    let (mut computer, own) = (Computer::new(), OwnDaemon::default());
    computer.start(THEIRS);
    let mut other = computer.lock().instance;
    other.started_at = "2026-01-02T00:09:00.000Z".into();
    assert_eq!(
        own.stop_confirmed(&other, &mut computer),
        Err(NotStopped::Changed)
    );
    assert_eq!(computer.signals, [0; 0]);
    let theirs = computer.lock().instance;
    assert_eq!(
        own.stop_confirmed(&theirs, &mut computer),
        Ok(Stopped::Ended)
    );
    assert_eq!(computer.signals, [THEIRS]);
}

#[test]
fn a_daemon_that_takes_over_meanwhile_is_left_alone() {
    let (mut computer, own) = started();
    computer.after(Duration::from_millis(300), |computer| {
        computer.start(THEIRS)
    });
    let ours = Pid::new(OURS).unwrap();
    assert_eq!(own.stop(&mut computer), Err(NotStopped::Replaced(ours)));
    assert_eq!(computer.signals, [OURS]);
    assert_eq!(computer.lock().instance.pid.number(), THEIRS);
}

#[test]
fn a_daemon_that_does_not_end_is_reported_and_not_killed() {
    let (mut computer, own) = started();
    computer.ends_after = None;
    let before = computer.uptime;
    let still = NotStopped::StillRunning(Pid::new(OURS).unwrap());
    assert_eq!(own.stop(&mut computer), Err(still));
    assert_eq!(computer.uptime - before, Duration::from_secs(15));
    assert_eq!(computer.signals, [OURS]);
    // It is still the app's, so a second try is possible.
    computer.ends_after = Some(Duration::ZERO);
    assert_eq!(own.stop(&mut computer), Ok(Stopped::Ended));
}

#[test]
fn the_app_and_the_first_process_never_get_a_signal() {
    for pid in [1, APP] {
        let (mut computer, own) = (Computer::new(), OwnDaemon::default());
        computer.start(pid);
        let instance = computer.lock().instance;
        let no = NotStopped::NoDaemon(instance.pid);
        assert_eq!(own.stop_confirmed(&instance, &mut computer), Err(no));
        assert_eq!(computer.signals, [0; 0]);
    }
}

#[test]
fn a_file_from_before_the_last_start_of_the_computer_names_nobody() {
    let mut computer = Computer::new();
    computer.start(THEIRS);
    let mut at = |ago: i64, boots: Option<(&str, &str)>| {
        let mut file = file(THEIRS);
        let started = computer.booted_at() - SignedDuration::from_secs(ago);
        file["startedAt"] = json!(started.to_string());
        if let Some((then, _)) = boots {
            file["bootId"] = json!(then);
        }
        computer.boot_id = boots.map(|(_, now)| now.to_owned());
        computer.lock = Some(file.to_string());
        running(&mut computer).unwrap().is_some()
    };
    assert!(at(5, None) && !at(6, None));
    // The name of the boot counts more. A paused machine has an older clock.
    assert!(at(3600, Some(("a", "a"))) && !at(0, Some(("a", "b"))));
}

#[test]
fn a_file_that_is_being_written_is_read_again() {
    let mut computer = Computer::new();
    computer.lock = Some(String::new());
    computer.after(Duration::from_millis(200), |computer| {
        computer.start(THEIRS)
    });
    assert!(running(&mut computer).unwrap().is_some());

    computer.lock = Some(String::new());
    assert_eq!(running(&mut computer), Ok(None));
    computer.lock = Some("{".into());
    let before = computer.uptime;
    assert_eq!(running(&mut computer), Err(Unreadable));
    assert_eq!(computer.uptime - before, Duration::from_millis(500));
}

#[test]
fn a_file_with_a_wrong_part_names_nobody() {
    let is_read = |name: &str, value: Option<Value>| {
        let mut file = file(THEIRS);
        match value {
            Some(value) => file[name] = value,
            None => drop(file.as_object_mut().unwrap().remove(name)),
        }
        Lock::parse(&file.to_string()).is_some()
    };
    for name in ["pid", "startedAt", "hostname", "uid", "listen"] {
        assert!(!is_read(name, None), "{name}");
    }
    for pid in [json!(0), json!(-1), json!(1.5), json!("7")] {
        assert!(!is_read("pid", Some(pid)));
    }
    for name in ["ownerEndpoint", "bootId", "desktopManaged", "heartbeat"] {
        assert!(!is_read(name, Some(Value::Null)), "{name}");
    }
    assert!(!is_read("heartbeat", Some(json!(false))));
    assert!(is_read("listen", Some(Value::Null)) && is_read("serverId", Some(Value::Null)));
    assert!(is_read("heartbeat", None) && is_read("somethingNew", Some(json!(1))));
}
