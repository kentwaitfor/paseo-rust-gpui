//! On a made-up computer. Nothing here reads a real folder or sends a signal.

use std::collections::BTreeSet;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use paseo_own_daemon::{
    Instance, Lock, Machine, NotStopped, OwnDaemon, Pid, Stopped, Unreadable, running,
};
use serde_json::{Value, json};

const APP: i32 = 50;
const OURS: i32 = 100;
const THEIRS: i32 = 200;

type Event = (Duration, Box<dyn FnOnce(&mut Computer)>);

struct Computer {
    lock: Option<String>,
    running: BTreeSet<i32>,
    signals: Vec<i32>,
    boot_id: Option<String>,
    uptime: Duration,
    /// How long a daemon needs to end after the signal. `None` if it never does.
    ends_after: Option<Duration>,
    later: Vec<Event>,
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

fn file(pid: i32) -> Value {
    json!({
        "pid": pid, "startedAt": "2026-01-02T00:10:00.000Z", "hostname": "h", "uid": 501,
        "listen": "127.0.0.1:1", "heartbeat": true, "desktopManaged": true,
    })
}

/// A computer where the app has started its daemon.
fn started() -> (Computer, OwnDaemon) {
    let (mut computer, mut own) = (Computer::new(), OwnDaemon::default());
    computer.start(OURS);
    assert!(own.started(Pid::new(OURS).unwrap(), &computer.lock()));
    (computer, own)
}

#[test]
fn the_app_stops_the_daemon_that_it_started() {
    let (mut computer, mut own) = started();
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
    let (mut computer, mut own) = (Computer::new(), OwnDaemon::default());
    computer.start(THEIRS);
    assert!(!own.started(Pid::new(OURS).unwrap(), &computer.lock()));
    assert_eq!(own.stop(&mut computer), Ok(Stopped::NotOurs));

    // Theirs took the folder after ours was gone.
    let (mut computer, mut own) = started();
    computer.running.remove(&OURS);
    computer.start(THEIRS);
    assert_eq!(own.stop(&mut computer), Ok(Stopped::NotOurs));
    assert_eq!(computer.signals, [0; 0]);
    assert!(computer.lock.is_some());
}

#[test]
fn a_daemon_of_somebody_else_can_end_by_itself() {
    let (mut computer, mut own) = (Computer::new(), OwnDaemon::default());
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
    let (mut computer, mut own) = (Computer::new(), OwnDaemon::default());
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
    let (mut computer, mut own) = started();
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
    let (mut computer, mut own) = started();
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
        let (mut computer, mut own) = (Computer::new(), OwnDaemon::default());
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
