//! The start of the app with a daemon of its own, beside others that it knows.

use std::thread;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, AppContext, Entity, TestAppContext, VisualTestContext, WeakEntity};
use paseo_hosts::{Reached, ServerId};
use paseo_ui::shell::Asked;
use tokio::runtime::Runtime;

use paseo_settings_view::HostChange;

use super::Daemons;
use super::finding_tests::{Way, at, way, way_at};
use crate::Kept;
use crate::local_daemon::tests::{DAEMON, Folder, finish};
use crate::local_daemon::{ForSettings, Local, quit};

/// What the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Logo,
    Failure,
    Welcome,
    App,
    /// Such as before the first frame.
    Nothing,
}

struct Try {
    app: TestAppContext,
    folder: Folder,
    kept: Kept,
    local: Entity<Local>,
    window: AnyWindowHandle,
    daemons: WeakEntity<Daemons>,
}

impl Try {
    /// The daemon of the app is this script. Another one, `two`, is known at this port.
    fn open(name: &str, script: &str, other: Option<u16>) -> Self {
        let folder = Folder::new(name);
        folder.write(script);
        let mut app = TestAppContext::single();
        let (kept, local) = folder.open(&mut app);
        if let Some(port) = other {
            let keep = |hosts: &mut paseo_hosts::Registry, now: &str| {
                let reached = Reached {
                    server_id: ServerId::new("two").unwrap(),
                    label: None,
                    connection: at(port),
                    password: None,
                };
                hosts.keep(reached, now);
            };
            kept.hosts.update(&mut app, |hosts, cx| {
                hosts.change(keep, cx);
            });
        }
        local.update(&mut app, Local::start_if_wanted);
        let (window, daemons) = crate::tests::open(&kept, &mut app);
        Self {
            app,
            folder,
            kept,
            local,
            window,
            daemons,
        }
    }

    fn shows(&mut self) -> Shows {
        self.app.executor().advance_clock(Duration::from_millis(50));
        self.app.run_until_parked();
        let mut window = VisualTestContext::from_window(self.window, &self.app);
        let mut has = |name: &'static str| window.debug_bounds(name).is_some();
        match () {
            () if has("startup-splash") => Shows::Logo,
            () if has("failed-start") => Shows::Failure,
            () if has("welcome-screen") => Shows::Welcome,
            () if has("agent-list-panel") => Shows::App,
            () => Shows::Nothing,
        }
    }

    #[track_caller]
    fn until(&mut self, wanted: Shows) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let shows = self.shows();
            if shows == wanted {
                return;
            }
            assert!(Instant::now() < deadline, "{shows:?} and not {wanted:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// For long enough that every try to connect has come to an end.
    #[track_caller]
    fn stays(&mut self, wanted: Shows) {
        for _ in 0..60 {
            assert_eq!(self.shows(), wanted);
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn let_it_start(&self) {
        std::fs::write(self.folder.0.join("go"), "").unwrap();
    }

    fn end(mut self) {
        self.app.update(quit);
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.folder.lock().exists() {
            assert!(Instant::now() < deadline, "it does not end");
            self.shows();
            thread::sleep(Duration::from_millis(10));
        }
    }
}

/// It starts only once [`Try::let_it_start`] says so.
fn slow() -> String {
    format!("while [ ! -e \"$(dirname \"$0\")/go\" ]; do sleep 0.05; done\n{DAEMON}")
}

/// Nobody listens there.
fn away(network: &Runtime) -> u16 {
    way(network, "two").port
}

#[test]
fn the_logo_stays_until_the_own_daemon_is_there() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let mut app = Try::open("logo", &slow(), Some(away(&network)));
    app.stays(Shows::Logo);
    app.let_it_start();
    // The other one is still away, and nobody can reach this one either.
    app.until(Shows::App);
    app.end();
}

#[test]
fn another_daemon_that_answers_is_enough() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let other: Way = way(&network, "two");
    let mut app = Try::open("other", &slow(), Some(other.port));
    // This one never tells its projects, so nobody knows if the setup opens.
    app.until(Shows::Logo);
    app.until(Shows::App);
    app.stays(Shows::App);
    app.let_it_start();
    let local = app.local.clone();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !app.folder.lock().exists() || crate::local_daemon::tests::is_busy(&local, &app.app) {
        assert!(Instant::now() < deadline, "it does not start");
        assert_eq!(app.shows(), Shows::App);
    }
    assert_eq!(app.shows(), Shows::App);
    let count = app
        .kept
        .hosts
        .read_with(&app.app, |hosts, _| hosts.all().len());
    assert_eq!(count, 2);
    app.end();
}

#[test]
fn a_failure_stays_until_another_daemon_answers() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let port = away(&network);
    let mut app = Try::open("failure", "exit 7", Some(port));
    app.until(Shows::Failure);
    app.stays(Shows::Failure);
    let _other = way_at(&network, "two", port);
    app.until(Shows::App);
}

#[test]
fn without_a_known_daemon_the_welcome_comes_only_if_nothing_starts() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let mut app = Try::open("none", &slow(), None);
    app.stays(Shows::Logo);
    app.let_it_start();
    app.until(Shows::App);
    app.end();

    let mut app = Try::open("nothing", "exit 7", None);
    app.until(Shows::Failure);
    app.kept
        .choices
        .clone()
        .update(&mut app.app, |choices, cx| {
            choices.change_desktop(|own| own.manage_daemon(false), cx);
        });
    app.local
        .clone()
        .update(&mut app.app, Local::start_if_wanted);
    app.until(Shows::Welcome);
}

#[test]
fn a_daemon_that_was_turned_on_opens_its_settings_once_it_is_connected() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let (other, own) = (way(&network, "two"), way(&network, "srv"));
    let port = own.port;
    // The program starts, but nobody can reach it yet.
    drop(own);
    let script = DAEMON.replace("127.0.0.1:1\"", &format!("127.0.0.1:{port}\""));
    let mut app = Try::open("on", &script, Some(other.port));
    app.until(Shows::App);

    let (local, daemons) = (app.local.clone(), app.daemons.clone());
    let started = app.app.update(|cx| ForSettings::of(&local).start(cx));
    let server = finish(&mut app.app, started).expect("it starts");
    app.app
        .update_window(app.window, |_, window, cx| {
            let _ = daemons.update(cx, |daemons, cx| {
                // The card that turns it on is in the settings.
                let _ = daemons
                    .shell
                    .update(cx, |_, cx| cx.emit(Asked::OpenSettings));
                daemons.change(HostChange::Show(server), window, cx);
            });
        })
        .unwrap();
    let is_open = |app: &mut Try| {
        app.shows();
        let mut window = VisualTestContext::from_window(app.window, &app.app);
        window.debug_bounds("host-page-connections-card").is_some()
    };
    for _ in 0..60 {
        assert!(!is_open(&mut app));
        thread::sleep(Duration::from_millis(10));
    }

    let _own = way_at(&network, "srv", port);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_open(&mut app) {
        assert!(Instant::now() < deadline, "its page does not open");
        thread::sleep(Duration::from_millis(10));
    }
    app.end();
}
