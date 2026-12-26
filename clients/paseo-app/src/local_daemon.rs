//! The daemon that the desktop app starts for itself. All windows share it, and it ends with the app
//! if nobody wants it to go on.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, AsyncApp, Context, Entity, FutureExt, SharedString, Task};
use paseo_client::hello::{ClientId, Introduction};
use paseo_help_view::Log;
use paseo_hosts::{Connection, Reached, ServerId};
use paseo_network::Client;
use paseo_own_daemon::{
    Address, Computer, Home, Instance, Lock, OwnDaemon, Pid, Ready, environment, running,
};
use paseo_protocol::WSClientType;
use paseo_settings_view::{
    Choices, Found, LocalDaemon, LocalHost, Log as LogEnd, NoStart, Process, Stage,
};
use paseo_ui::shell::Shell;

use crate::daemon::address;
use crate::hosts::Hosts;
use crate::{Kept, say};

/// How often to ask which host it is, until that is known.
const PAUSE: Duration = Duration::from_secs(1);
/// How long a running daemon has for telling its version.
const PATIENCE: Duration = Duration::from_millis(1500);
/// How many lines of the log are shown.
const LINES: usize = 100;
/// GPUI gives the connections this time to say goodbye, before it waits for the daemon.
const GOODBYE: Duration = Duration::from_millis(60);

/// How the start that belongs to the start of the app goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Start {
    /// Nothing starts, or it is done.
    Over,
    Running,
    Failed {
        why: SharedString,
        log: Log,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quit {
    No,
    /// The app waits for the daemon to end.
    Waits,
}

pub(crate) struct Local {
    own: OwnDaemon,
    computer: Computer,
    home: PathBuf,
    hosts: Entity<Hosts>,
    choices: Entity<Choices>,
    host: LocalHost,
    start: Start,
    quit: Quit,
    _ask: Task<()>,
}

/// Where the daemon's program is. Without one, the app only looks for a daemon that is already
/// there. A package has it beside the app.
fn program() -> Option<PathBuf> {
    if let Some(chosen) = std::env::var_os("PASEO_APP_DAEMON_PROGRAM") {
        return Some(chosen.into()).filter(|chosen: &PathBuf| !chosen.as_os_str().is_empty());
    }
    let beside = std::env::current_exe().ok()?.with_file_name("paseo-daemon");
    beside.is_file().then_some(beside)
}

/// Somebody who names a daemon wants no other one.
fn names_another() -> bool {
    std::env::var_os("PASEO_LOCAL_DAEMON").is_some()
}

/// The daemon of this app, if it has one.
pub(crate) fn find(
    hosts: &Entity<Hosts>,
    choices: &Entity<Choices>,
    cx: &mut App,
) -> Option<Entity<Local>> {
    let program = program().filter(|_| !names_another())?;
    let user = std::env::var_os("HOME").map(PathBuf::from);
    let chosen = std::env::var_os("PASEO_APP_DAEMON_HOME").filter(|home| !home.is_empty());
    match Home::find(user, chosen) {
        Ok(home) => Some(Local::open(home, program, variables(), hosts, choices, cx)),
        Err(why) => {
            say(&format!("The app has no daemon of its own. {why}"));
            None
        }
    }
}

/// The user's, as their shell sets them. An app from the Dock has only a few, so the daemon would
/// not find the programs of the agents. As in Paseo, the first window waits for the shell.
fn variables() -> Vec<(OsString, OsString)> {
    match paseo_shell_environment::of_shell() {
        Ok(answer) => {
            // What the shell said may be private, so only the reason goes into the log.
            for failure in &answer.failures {
                say(&format!(
                    "The shell told no variables: {:?}",
                    failure.reason
                ));
            }
            let all = answer.variables.into_iter();
            all.map(|(name, value)| (name.into(), value.into()))
                .collect()
        }
        Err(why) => {
            say(&format!(
                "The shell can't be asked for its variables: {why}"
            ));
            std::env::vars_os().collect()
        }
    }
}

/// Work that waits must not hold up the windows. It can take minutes, so it gets a thread.
async fn aside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    let (done, waiting) = tokio::sync::oneshot::channel();
    let thread = std::thread::Builder::new().spawn(move || {
        // Nobody may wait for it any more.
        let _ = done.send(work());
    });
    thread.map_err(|why| why.to_string())?;
    waiting.await.map_err(|why| why.to_string())
}

impl Local {
    pub(crate) fn open(
        home: Home,
        program: PathBuf,
        variables: impl IntoIterator<Item = (OsString, OsString)>,
        hosts: &Entity<Hosts>,
        choices: &Entity<Choices>,
        cx: &mut App,
    ) -> Entity<Self> {
        let folder = home.path().to_owned();
        let variables = environment(variables, &home, None);
        let computer = Computer::new(home, program, variables);
        cx.new(|cx| {
            // Such as from the Dock, or because the last window closed. Then there is nothing left
            // that could show how it goes, and GPUI gives no more time than this takes.
            cx.on_app_quit(|local: &mut Self, cx| {
                let end = (local.quit == Quit::No && !local.goes_on(cx))
                    .then(|| (local.own.clone(), local.computer.clone()));
                let goodbye = cx.background_executor().timer(GOODBYE);
                async move {
                    let Some((own, mut computer)) = end else {
                        return;
                    };
                    goodbye.await;
                    if let Err(why) = own.stop(&mut computer) {
                        say(&format!("The app's daemon was not stopped: {why}"));
                    }
                }
            })
            .detach();
            Self {
                own: OwnDaemon::default(),
                _ask: Self::ask_who(computer.clone(), cx),
                computer,
                home: folder,
                hosts: hosts.clone(),
                choices: choices.clone(),
                host: LocalHost::Unknown,
                start: Start::Over,
                quit: Quit::No,
            }
        })
    }

    fn ask_who(computer: Computer, cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |local, cx| {
            loop {
                let mut computer = computer.clone();
                let found = aside(move || running(&mut computer).map_err(|why| why.to_string()));
                let host = match found.await.flatten() {
                    Ok(lock) => lock
                        .and_then(|lock| ServerId::new(&lock.server_id?))
                        .map_or(LocalHost::None, LocalHost::Is),
                    Err(_) => LocalHost::Unknown,
                };
                let is_known = matches!(host, LocalHost::Is(_));
                let told = local.update(cx, |local, cx| {
                    if local.host != host {
                        local.host = host;
                        cx.notify();
                    }
                });
                if is_known || told.is_err() {
                    break;
                }
                cx.background_executor().timer(PAUSE).await;
            }
        })
    }

    pub(crate) const fn host(&self) -> &LocalHost {
        &self.host
    }

    pub(crate) const fn start(&self) -> &Start {
        &self.start
    }

    /// Whether the daemon may outlive the app.
    fn goes_on(&self, cx: &App) -> bool {
        self.choices.read(cx).desktop().keeps_daemon()
    }

    /// For the start of the app, and for another try after it failed.
    pub(crate) fn start_if_wanted(&mut self, cx: &mut Context<Self>) {
        if self.start == Start::Running {
            return;
        }
        if !self.choices.read(cx).desktop().manages_daemon() {
            return self.over(Start::Over, cx);
        }
        self.over(Start::Running, cx);
        let started = self.bring_up(cx);
        let home = self.home.clone();
        cx.spawn(async move |local, cx| {
            let start = match started.await {
                Ok(_) => Start::Over,
                Err((_, why)) => {
                    let log = aside(move || end_of_log(&home)).await.unwrap_or_default();
                    Start::Failed {
                        why: why.into(),
                        log: Log {
                            path: log.path,
                            text: log.text,
                        },
                    }
                }
            };
            let _ = local.update(cx, |local, cx| local.over(start, cx));
        })
        .detach();
    }

    fn over(&mut self, start: Start, cx: &mut Context<Self>) {
        if self.start != start {
            self.start = start;
            cx.notify();
        }
    }

    /// Ends once the daemon is in the list of hosts.
    fn bring_up(&self, cx: &Context<Self>) -> Task<Result<ServerId, (NoStart, String)>> {
        if !self.choices.read(cx).desktop().manages_daemon() {
            let why = "Built-in daemon management is disabled.".into();
            return Task::ready(Err((NoStart::NotStarted, why)));
        }
        let (own, mut computer) = (self.own.clone(), self.computer.clone());
        let hosts = self.hosts.clone();
        cx.spawn(async move |_, cx| {
            let ready = aside(move || own.start(&mut computer).map_err(|why| why.to_string()));
            let kept = match ready.await.flatten() {
                Ok(ready) => hosts
                    .update(cx, |hosts, cx| keep(ready, hosts, cx))
                    .map_err(|why| (NoStart::NotKept, why)),
                Err(why) => Err((NoStart::NotStarted, why)),
            };
            if let Err((_, why)) = &kept {
                say(&format!("The app's daemon did not start: {why}"));
            }
            kept
        })
    }

    fn end(&self, cx: &Context<Self>) -> Task<Result<(), String>> {
        let (own, mut computer) = (self.own.clone(), self.computer.clone());
        cx.spawn(async move |_, _| {
            let ended = aside(move || own.stop(&mut computer).map_err(|why| why.to_string()));
            told("The app's daemon was not stopped", ended.await.flatten())
        })
    }

    fn end_seen(&self, seen: &Process, cx: &Context<Self>) -> Task<Result<(), String>> {
        let Some(pid) = Pid::new(seen.pid) else {
            return Task::ready(Err(format!("{} is no daemon.", seen.pid)));
        };
        let seen = Instance {
            pid,
            started_at: seen.started_at.clone(),
        };
        let (own, mut computer) = (self.own.clone(), self.computer.clone());
        cx.spawn(async move |_, _| {
            let ended = aside(move || {
                let ended = own.stop_confirmed(&seen, &mut computer);
                ended.map_err(|why| why.to_string())
            });
            told("The daemon was not stopped", ended.await.flatten())
        })
    }

    fn look(&self, cx: &Context<Self>) -> Task<Result<Found, String>> {
        let (own, mut computer) = (self.own.clone(), self.computer.clone());
        let home = self.home.clone();
        cx.spawn(async move |_, cx| {
            let looked = aside(move || {
                let lock = running(&mut computer).map_err(|why| why.to_string())?;
                let is_own = lock.as_ref().is_some_and(|lock| own.owns(lock));
                Ok((lock, is_own, end_of_log(&home), home))
            });
            let (lock, is_own, log, home) = looked.await.flatten()?;
            let version = match &lock {
                Some(lock) => version(lock, cx).await,
                None => None,
            };
            let stage = match &lock {
                None => Stage::Stopped,
                Some(lock) if lock.listen.is_none() => Stage::Starting,
                Some(_) => Stage::Running,
            };
            Ok(Found {
                stage,
                process: lock.map(|lock| Process {
                    pid: lock.instance.pid.number(),
                    started_at: lock.instance.started_at,
                }),
                home: home.display().to_string(),
                version,
                is_own,
                log,
            })
        })
    }
}

fn told(problem: &str, ended: Result<impl Sized, String>) -> Result<(), String> {
    ended.map(drop).inspect_err(|why| {
        say(&format!("{problem}: {why}"));
    })
}

/// The app prefers the daemon's own socket, but it leaves another way to a known host as it is.
fn keep(ready: Ready, hosts: &mut Hosts, cx: &mut Context<Hosts>) -> Result<ServerId, String> {
    let id = ServerId::new(&ready.server_id)
        .ok_or_else(|| "Desktop daemon did not return a server id.".to_owned())?;
    let (at, is_owner) = match &ready.address {
        Address::Owner(at) => (at, true),
        Address::Listen(at) => (at, false),
    };
    let connection = Connection::from_listen(at);
    let known = hosts.find(id.as_str());
    let is_kept = known.is_some_and(|known| {
        let own = connection.as_ref().filter(|_| is_owner);
        own.is_none_or(|own| known.preferred() == own)
    });
    if is_kept {
        return Ok(id);
    }
    let connection = connection
        .ok_or_else(|| format!("Desktop daemon returned an unsupported listen address: {at}"))?;
    let reached = Reached {
        server_id: id.clone(),
        label: Some(ready.host_name),
        connection,
        password: None,
    };
    let keep = |hosts: &mut paseo_hosts::Registry, now: &str| {
        if is_owner {
            hosts.keep_preferred(reached, now);
        } else {
            hosts.keep(reached, now);
        }
    };
    hosts.change(keep, cx);
    Ok(id)
}

/// Asks the daemon itself. One with a password does not say it at every address.
async fn version(lock: &Lock, cx: &AsyncApp) -> Option<String> {
    let listen = lock.listen.as_ref()?;
    let at = Connection::from_listen(lock.owner_endpoint.as_ref().unwrap_or(listen))?;
    // The daemon would take another connection of the same client for a new start of the app.
    let id = ClientId::new(&format!("cid_{}", uuid::Uuid::new_v4().simple()))?;
    let client = Client::start(
        address(&at, None)?,
        Introduction::new(id, WSClientType::Cli),
    );
    client.set_reconnects(false);
    let connected = client.connect();
    let connected = connected.with_timeout(PATIENCE, cx.background_executor());
    let is_there = matches!(connected.await, Ok(Ok(())));
    let server = client.status().server.filter(|_| is_there);
    client.close();
    server?.version.clone()
}

/// As in Paseo, always this file.
fn end_of_log(home: &Path) -> LogEnd {
    let path = home.join("daemon.log");
    let text = fs::read(&path).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<_> = text.split('\n').filter(|line| !line.is_empty()).collect();
    LogEnd {
        path: path.display().to_string(),
        text: lines[lines.len().saturating_sub(LINES)..].join("\n"),
    }
}

/// What the settings use of it.
pub(crate) struct ForSettings(pub(crate) Entity<Local>);

impl ForSettings {
    pub(crate) fn of(local: &Entity<Local>) -> Rc<dyn LocalDaemon> {
        Rc::new(Self(local.clone()))
    }

    fn ask<T: 'static>(
        &self,
        cx: &App,
        ask: impl FnOnce(&mut Local, &mut Context<Local>) -> Task<T> + 'static,
    ) -> Task<T> {
        let local = self.0.clone();
        cx.spawn(async move |cx| local.update(cx, ask).await)
    }
}

impl LocalDaemon for ForSettings {
    fn look(&self, cx: &App) -> Task<Result<Found, String>> {
        self.ask(cx, |local, cx| local.look(cx))
    }

    fn start(&self, cx: &App) -> Task<Result<ServerId, NoStart>> {
        let started = self.ask(cx, |local, cx| local.bring_up(cx));
        cx.spawn(async move |_| started.await.map_err(|(what, _)| what))
    }

    fn stop(&self, cx: &App) -> Task<Result<(), String>> {
        self.ask(cx, |local, cx| local.end(cx))
    }

    fn stop_seen(&self, seen: Process, cx: &App) -> Task<Result<(), String>> {
        self.ask(cx, move |local, cx| local.end_seen(&seen, cx))
    }

    fn status(&self, _: &App) -> Task<Result<String, String>> {
        Task::ready(Err("This version has no command line tool yet.".into()))
    }
}

/// Ends the app, after its daemon if that belongs to it. As in Paseo, whoever asks a second time
/// waits no longer.
pub(crate) fn quit(cx: &mut App) {
    let local = cx.try_global::<Kept>().and_then(|kept| kept.local.clone());
    let Some(local) = local.filter(|local| {
        let local = local.read(cx);
        local.quit == Quit::No && !local.goes_on(cx)
    }) else {
        return cx.quit();
    };
    let ended = local.update(cx, |local, cx| {
        local.quit = Quit::Waits;
        let (own, mut computer) = (local.own.clone(), local.computer.clone());
        let is_own = aside(move || {
            running(&mut computer).is_ok_and(|lock| lock.is_some_and(|lock| own.owns(&lock)))
        });
        cx.spawn(async move |local, cx| {
            if is_own.await != Ok(true) {
                return;
            }
            cx.update(cover_windows);
            if let Ok(ended) = local.update(cx, |local, cx| local.end(cx)) {
                // The log has it, and the app ends in any case.
                let _: Result<(), String> = ended.await;
            }
        })
    });
    cx.spawn(async move |cx| {
        ended.await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Whether the app only waits for its daemon.
pub(crate) fn is_quitting(cx: &App) -> bool {
    let local = cx.try_global::<Kept>().and_then(|kept| kept.local.as_ref());
    local.is_some_and(|local| local.read(cx).quit == Quit::Waits)
}

fn cover_windows(cx: &mut App) {
    for window in cx.windows() {
        if let Some(window) = window.downcast::<Shell>() {
            // It may be closed by now.
            let _ = window.update(cx, |shell, _, cx| shell.quit(cx));
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    use gpui::TestAppContext;

    use super::*;
    use crate::tests as app_tests;

    /// It says where it can be reached, and ends after a signal. Nobody listens at that port.
    pub(crate) const DAEMON: &str = r#"
at=$(date -u +%Y-%m-%dT%H:%M:%S.000Z)
echo "one" > "$PASEO_HOME/daemon.log"
printf '{"pid":%s,"startedAt":"%s","hostname":"box","uid":1,"listen":"127.0.0.1:1","serverId":"srv"}' \
    $$ "$at" > "$PASEO_HOME/new"
trap 'exit 0' TERM
mv "$PASEO_HOME/new" "$PASEO_HOME/paseo.pid"
while :; do sleep 0.1; done
"#;

    pub(crate) struct Folder(pub(crate) PathBuf);

    impl Folder {
        pub(crate) fn new(name: &str) -> Self {
            let folder = std::env::temp_dir()
                .join(format!("paseo-app-daemon-{name}-{}", std::process::id()));
            // One that was left over would hold another daemon's file.
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }

        pub(crate) fn write(&self, script: &str) {
            let program = self.0.join("daemon");
            // A shell reads its script bit by bit, so the one of a running daemon must stay.
            let _ = fs::remove_file(&program);
            fs::write(&program, format!("#!/bin/sh\n{script}")).expect("a script");
            fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).expect("permissions");
        }

        fn home(&self) -> Home {
            Home::find(Some(self.0.clone()), None).expect("a home")
        }

        pub(crate) fn lock(&self) -> PathBuf {
            self.home().path().join("paseo.pid")
        }

        /// An app with this daemon. It gets no variables of the user.
        pub(crate) fn open(&self, app: &mut TestAppContext) -> (Kept, Entity<Local>) {
            let mut kept = app_tests::start(app);
            let home = self.home();
            let shell = [("PATH".into(), "/usr/bin:/bin".into())];
            let program = self.0.join("daemon");
            let local =
                app.update(|cx| Local::open(home, program, shell, &kept.hosts, &kept.choices, cx));
            kept.local = Some(local.clone());
            app.update(|cx| cx.set_global(kept.clone()));
            (kept, local)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn wait(app: &mut TestAppContext, what: &str, is_so: impl Fn(&TestAppContext) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !is_so(app) {
            assert!(Instant::now() < deadline, "too late: {what}");
            app.executor().advance_clock(Duration::from_millis(20));
            app.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub(crate) fn finish<T: 'static>(app: &mut TestAppContext, task: Task<T>) -> T {
        let done = Rc::new(std::cell::RefCell::new(None));
        let result = done.clone();
        app.update(|cx| {
            cx.spawn(async move |_| {
                let value = task.await;
                *result.borrow_mut() = Some(value);
            })
            .detach();
        });
        wait(app, "an answer", |_| done.borrow().is_some());
        done.take().expect("an answer")
    }

    pub(crate) fn is_busy(local: &Entity<Local>, app: &TestAppContext) -> bool {
        local.read_with(app, |local, _| local.start == Start::Running)
    }

    fn is_over(local: &Entity<Local>, app: &TestAppContext) -> bool {
        local.read_with(app, |local, _| local.start == Start::Over)
    }

    #[test]
    fn it_starts_with_the_app_and_ends_with_it() {
        let network = tokio::runtime::Runtime::new().unwrap();
        let _guard = network.enter();
        let folder = Folder::new("whole");
        folder.write(DAEMON);
        let mut app = TestAppContext::single();
        let (kept, local) = folder.open(&mut app);
        local.update(&mut app, Local::start_if_wanted);
        wait(&mut app, "the start", |app| is_over(&local, app));
        kept.hosts.read_with(&app, |hosts, _| {
            let host = hosts.find("srv").expect("it is in the list");
            assert_eq!(host.label(), "box");
        });
        let id = LocalHost::Is(ServerId::new("srv").unwrap());
        wait(&mut app, "its ID", |app| {
            local.read_with(app, |local, _| *local.host() == id)
        });

        let found = local.update(&mut app, |local, cx| local.look(cx));
        let found = finish(&mut app, found).expect("it can be seen");
        assert_eq!((found.stage, found.is_own), (Stage::Running, true));
        assert_eq!((found.log.text.as_str(), found.version), ("one", None));

        // The next start of the app finds it, and leaves it alone when it quits.
        let (_, next) = folder.open(&mut app);
        next.update(&mut app, Local::start_if_wanted);
        wait(&mut app, "the other start", |app| is_over(&next, app));
        app.update(quit);
        assert!(app.update(|cx| is_quitting(cx)));
        let ended = next.update(&mut app, |next, cx| next.end(cx));
        assert_eq!(finish(&mut app, ended), Ok(()));
        assert!(folder.lock().exists());

        // Whoever wants it to go on is heard.
        app.update(|cx| cx.set_global(kept.clone()));
        let keep = |keeps: bool, app: &mut TestAppContext| {
            kept.choices.update(app, |choices, cx| {
                choices.change_desktop(|own| own.keep_daemon(keeps), cx);
            });
        };
        keep(true, &mut app);
        app.update(quit);
        assert!(!app.update(|cx| is_quitting(cx)));
        app.run_until_parked();
        assert!(folder.lock().exists());

        keep(false, &mut app);
        app.update(quit);
        assert!(app.update(|cx| is_quitting(cx)));
        wait(&mut app, "the end", |_| !folder.lock().exists());
    }

    /// Such as from the Dock. Nothing asks the app before.
    #[test]
    fn it_ends_when_the_system_ends_the_app() {
        let folder = Folder::new("system");
        folder.write(DAEMON);
        let mut app = TestAppContext::single();
        let (_, local) = folder.open(&mut app);
        local.update(&mut app, Local::start_if_wanted);
        wait(&mut app, "the start", |app| is_over(&local, app));
        assert!(folder.lock().exists());
        app.quit();
        assert!(!folder.lock().exists());
    }

    #[test]
    fn a_window_says_why_it_did_not_start() {
        let network = tokio::runtime::Runtime::new().unwrap();
        let _guard = network.enter();
        let folder = Folder::new("fails");
        folder.write("echo why > \"$PASEO_HOME/daemon.log\"\nexit 7");
        let mut app = TestAppContext::single();
        let (kept, local) = folder.open(&mut app);
        local.update(&mut app, Local::start_if_wanted);
        let (_, daemons) = app_tests::open(&kept, &mut app);
        let has_failed = |app: &TestAppContext| {
            daemons
                .read_with(app, |daemons, _| daemons.says_why_it_failed())
                .unwrap()
        };
        wait(&mut app, "the failure", has_failed);
        local.read_with(&app, |local, _| {
            let Start::Failed { why, log } = &local.start else {
                panic!("{:?}", local.start);
            };
            assert!(why.contains("exit 7"), "{why}");
            assert_eq!(log.text, "why");
        });

        folder.write(DAEMON);
        local.update(&mut app, Local::start_if_wanted);
        assert!(!has_failed(&app));
        wait(&mut app, "the start", |app| is_over(&local, app));
        app.update(quit);
        wait(&mut app, "the end", |_| !folder.lock().exists());
    }

    #[test]
    fn nothing_starts_if_somebody_else_manages_it() {
        let folder = Folder::new("off");
        folder.write(DAEMON);
        let mut app = TestAppContext::single();
        let (kept, local) = folder.open(&mut app);
        kept.choices.update(&mut app, |choices, cx| {
            choices.change_desktop(|own| own.manage_daemon(false), cx);
        });
        local.update(&mut app, Local::start_if_wanted);
        assert!(is_over(&local, &app));
        let started = local.update(&mut app, |local, cx| local.bring_up(cx));
        let (what, why) = finish(&mut app, started).expect_err("it is off");
        assert_eq!(what, NoStart::NotStarted);
        assert_eq!(why, "Built-in daemon management is disabled.");
        assert!(!folder.lock().exists());
        wait(&mut app, "nobody", |app| {
            local.read_with(app, |local, _| *local.host() == LocalHost::None)
        });
    }

    #[test]
    fn the_app_prefers_its_socket() {
        let mut app = TestAppContext::single();
        let kept = app_tests::start(&mut app);
        let ready = |address| Ready {
            server_id: "srv".into(),
            host_name: "box".into(),
            address,
        };
        let mut told = |address| {
            let kept = kept.hosts.update(&mut app, |hosts, cx| {
                let kept = keep(ready(address), hosts, cx);
                let host = hosts.find("srv");
                (kept, host.map(|host| host.preferred().clone()))
            });
            (kept.0.map(drop), kept.1)
        };
        let nowhere = told(Address::Listen("nowhere".into()));
        let why = "Desktop daemon returned an unsupported listen address: nowhere";
        assert_eq!(nowhere, (Err(why.into()), None));
        let tcp = Connection::from_listen("127.0.0.1:1");
        assert_eq!(told(Address::Listen("127.0.0.1:1".into())), (Ok(()), tcp));
        let socket = Connection::from_listen("/made/up.sock");
        let owner = told(Address::Owner("/made/up.sock".into()));
        assert_eq!(owner, (Ok(()), socket.clone()));
        // A plain address changes nothing for a host that is known.
        assert_eq!(
            told(Address::Listen("127.0.0.1:2".into())),
            (Ok(()), socket)
        );
    }
}
