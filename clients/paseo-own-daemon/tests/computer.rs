//! With real processes. The daemon is a small shell script in a temporary folder.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{env, fs, process};

use paseo_own_daemon::{
    Address, Computer, Home, Launcher, Machine, NotStarted, OwnDaemon, Stopped, environment,
    running,
};

/// It says where it can be reached, and ends after a signal.
const DAEMON: &str = r#"
at=$(date -u +%Y-%m-%dT%H:%M:%S.000Z)
write() {
    printf '{"pid":%s,"startedAt":"%s","hostname":"h","uid":1,"listen":%s,"serverId":"srv"}' \
        $$ "$at" "$1" > "$PASEO_HOME/new"
    mv "$PASEO_HOME/new" "$PASEO_HOME/paseo.pid"
}
pwd > "$PASEO_HOME/folder"
trap 'exit 0' TERM
write null
sleep 0.3
write '"127.0.0.1:1"'
while :; do sleep 0.1; done
"#;

/// One test at a time. A program that starts in one can hold a script open that another just wrote, and
/// then Linux does not run it.
static TURN: Mutex<()> = Mutex::new(());

struct Folder(PathBuf, #[expect(dead_code)] MutexGuard<'static, ()>);

impl Folder {
    fn new(name: &str) -> Self {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = env::temp_dir().join(format!("paseo-computer-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder, turn)
    }

    fn home(&self) -> PathBuf {
        self.0.join(".paseo-rust")
    }

    fn computer(&self, script: &str) -> Computer {
        let program = self.0.join("daemon");
        // A shell reads its script bit by bit, so the one of a running daemon must stay as it is.
        let _ = fs::remove_file(&program);
        fs::write(&program, format!("#!/bin/sh\n{script}")).expect("a script");
        fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).expect("permissions");
        let home = Home::find(Some(self.0.clone()), None).expect("a home");
        let shell = [("PATH".into(), "/usr/bin:/bin".into())];
        let variables = environment(shell, &home, None);
        Computer::new(home, program, variables)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_real_process_is_started_found_and_stopped() {
    let folder = Folder::new("start");
    let mut computer = folder.computer(DAEMON);
    let own = OwnDaemon::default();
    let ready = own.start(&mut computer).expect("a daemon");
    assert_eq!(ready.server_id, "srv");
    assert_eq!(ready.address, Address::Listen("127.0.0.1:1".into()));
    let mode = fs::metadata(folder.home()).expect("a folder").permissions();
    assert_eq!(mode.mode() & 0o777, 0o700);
    let at = fs::read_to_string(folder.home().join("folder")).expect("a file");
    let at = PathBuf::from(at.trim()).canonicalize().expect("a folder");
    assert_eq!(at, folder.home().canonicalize().expect("a folder"));

    // The next start of the app finds it, and it isn't that one's.
    let mut next = folder.computer("exit 1");
    let other = OwnDaemon::default();
    assert_eq!(other.start(&mut next), Ok(ready));
    assert_eq!(other.stop(&mut next), Ok(Stopped::NotOurs));

    assert_eq!(own.stop(&mut computer), Ok(Stopped::Ended));
    assert!(!folder.home().join("paseo.pid").exists());
    assert_eq!(own.stop(&mut computer), Ok(Stopped::WasNotRunning));
}

#[test]
fn a_daemon_that_ends_by_itself_is_gone() {
    let folder = Folder::new("gone");
    let script = DAEMON.replace("while :; do sleep 0.1; done", "sleep 0.3");
    let mut computer = folder.computer(&script);
    let own = OwnDaemon::default();
    own.start(&mut computer).expect("a daemon");
    // Until then it has to be found. Afterwards it must not seem to run on.
    let found = running(&mut computer).expect("a file").expect("a daemon");
    let deadline = computer.uptime() + Duration::from_secs(10);
    while running(&mut computer) == Ok(Some(found.clone())) {
        assert!(computer.uptime() < deadline, "it still seems to run");
        computer.wait(Duration::from_millis(50));
    }
    assert_eq!(own.stop(&mut computer), Ok(Stopped::WasNotRunning));
}

#[test]
fn a_failure_has_the_last_lines_of_the_log() {
    let folder = Folder::new("fail");
    let script = r#"
echo '{"log":{"file":{"path":"own.log"}}}' > "$PASEO_HOME/config.json"
i=0; while [ $i -lt 40 ]; do i=$((i+1)); echo "line $i"; done > "$PASEO_HOME/own.log"
exit 7"#;
    let failure = OwnDaemon::default().start(&mut folder.computer(script));
    let Err(NotStarted::Failed { why, log, lines }) = failure else {
        panic!("{failure:?}");
    };
    assert_eq!(
        (why.as_str(), log),
        ("exit 7", folder.home().join("own.log"))
    );
    // The last one is empty, as in Paseo.
    assert_eq!(lines.lines().next(), Some("line 12"));
    assert!(lines.ends_with("line 40\n"));

    let mut computer = folder.computer("");
    fs::remove_file(folder.0.join("daemon")).expect("a script");
    let failure = OwnDaemon::default().start(&mut computer);
    assert!(
        matches!(failure, Err(NotStarted::Failed { .. })),
        "{failure:?}"
    );
}

#[test]
fn a_launched_process_can_be_killed() {
    let folder = Folder::new("kill");
    let mut computer = folder.computer("trap '' TERM\nwhile :; do sleep 0.1; done");
    let child = computer.launch().expect("a process");
    assert!(computer.exists(child) && computer.ended(child).is_none());
    computer.kill(child);
    while computer.ended(child).is_none() {
        computer.wait(Duration::from_millis(10));
    }
    assert_eq!(computer.ended(child).as_deref(), Some("exit 1"));
    assert!(!computer.exists(child));
}
