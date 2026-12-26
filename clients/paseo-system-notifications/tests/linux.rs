//! Shows notices on a made-up desktop. The tests bring their own D-Bus, so nothing gets out.
#![cfg(target_os = "linux")]

use std::collections::{BTreeMap, HashMap};
use std::os::unix::net::UnixListener;
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use std::{env, thread};

use paseo_notifications::{Board, Destination, Notice, NoticeId, Place, Sent};
use paseo_system_notifications::{App, Event, Linux};
use zbus::OwnedVariant;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, block_on, connection, fdo, interface};

const ADDRESS: &str = "DBUS_SESSION_BUS_ADDRESS";

/// What the desktop does with a notice.
#[derive(Clone, Copy)]
enum Does {
    Click,
    Close,
    Refuse,
}

/// All of it but the ID and the time.
#[derive(Debug, PartialEq, Eq)]
struct Got {
    app: String,
    title: String,
    body: String,
    actions: Vec<String>,
    hints: BTreeMap<String, String>,
}

struct Bus {
    listens: Sender<()>,
}

#[interface(name = "org.freedesktop.DBus")]
impl Bus {
    fn hello(&self) -> &'static str {
        ":1.1"
    }

    fn add_match(&self, _rule: &str) {
        self.listens.send(()).unwrap();
    }
}

struct Desktop {
    does: Does,
    can: Vec<String>,
    got: Sender<Got>,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Desktop {
    fn get_capabilities(&self) -> Vec<String> {
        self.can.clone()
    }

    #[expect(clippy::too_many_arguments, reason = "D-Bus has them")]
    fn notify(
        &self,
        app: String,
        _replaces: u32,
        _icon: String,
        title: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        _time: i32,
    ) -> fdo::Result<u32> {
        if matches!(self.does, Does::Refuse) {
            return Err(fdo::Error::Failed("no room".into()));
        }
        let hints = hints.into_iter();
        let hints = hints.map(|(name, value)| (name, value.to_string()));
        let got = Got {
            app,
            title,
            body,
            actions,
            hints: hints.collect(),
        };
        self.got.send(got).unwrap();
        Ok(7)
    }

    #[zbus(signal)]
    async fn action_invoked(at: &SignalEmitter<'_>, id: u32, action: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_closed(at: &SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
}

async fn signal(connection: &Connection, does: Does) -> zbus::Result<()> {
    let at = SignalEmitter::new(connection, "/org/freedesktop/Notifications")?;
    // Another app has notices too.
    Desktop::action_invoked(&at, 6, "default").await?;
    Desktop::notification_closed(&at, 6, 2).await?;
    match does {
        Does::Click => Desktop::action_invoked(&at, 7, "default").await,
        Does::Close | Does::Refuse => Desktop::notification_closed(&at, 7, 2).await,
    }
}

/// Runs the test `name` again, in a process that knows only this bus.
fn on_a_desktop(name: &str, does: Does, can: &[&str], test: impl FnOnce(Receiver<Got>)) {
    let folder = env::temp_dir().join(format!("paseo-notices-{}-{name}", std::process::id()));
    let own = "PASEO_TEST_BUS";
    let Ok(socket) = env::var(own) else {
        std::fs::create_dir_all(&folder).unwrap();
        let socket = folder.join("bus");
        let done = Command::new(env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(own, &socket)
            .env(ADDRESS, format!("unix:path={}", socket.display()))
            .status();
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(done.unwrap().success());
        return;
    };
    let (got, gets) = channel();
    let listener = UnixListener::bind(socket).unwrap();
    let can: Vec<_> = can.iter().map(|&one| one.to_owned()).collect();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let (listens, listening) = channel();
            let desktop = Desktop {
                does,
                can: can.clone(),
                got: got.clone(),
            };
            let connection = connection::Builder::unix_stream(stream.unwrap())
                .server(zbus::Guid::generate())
                .p2p()
                .serve_at("/org/freedesktop/DBus", Bus { listens })
                .serve_at("/org/freedesktop/Notifications", desktop);
            thread::spawn(move || {
                let connection = block_on(connection.build()).unwrap();
                // The app listens for two signals.
                if listening.recv().is_err() || listening.recv().is_err() {
                    return;
                }
                // It may miss the first ones, because it needs a moment more until it hears them.
                while block_on(signal(&connection, does)).is_ok() {
                    thread::sleep(Duration::from_millis(20));
                }
            });
        }
    });
    test(gets);
}

fn board() -> (Board<Linux>, Receiver<Event>) {
    let (tell, told) = channel();
    let app = App {
        name: "Paseo".into(),
        desktop_entry: Some("paseo".into()),
        picture: Some("/usr/share/paseo.png".into()),
    };
    let system = Linux::new(app, || true, move |event| tell.send(event).unwrap());
    let mut board = Board::new(system, Place::Desktop { plays_sound: false });
    let _ = board.can_open();
    (board, told)
}

fn notice() -> Notice {
    Notice {
        title: "Agent finished".into(),
        body: "All <b>done</b>".into(),
        opens: Some(Destination::Host { host: "h".into() }),
    }
}

fn next<T>(from: &Receiver<T>) -> T {
    from.recv_timeout(Duration::from_secs(20)).unwrap()
}

#[test]
fn a_click_opens_what_it_is_about() {
    let can = ["body", "actions", "x-canonical-append"];
    on_a_desktop(
        "a_click_opens_what_it_is_about",
        Does::Click,
        &can,
        |gets| {
            let (mut board, told) = board();
            assert_eq!(board.tell(notice()), Sent::Shown);
            let process = std::process::id().to_string();
            let hints = [
                ("desktop-entry", "\"paseo\""),
                ("image-path", "\"/usr/share/paseo.png\""),
                ("sender-pid", &process),
                ("urgency", "byte 0x01"),
                ("x-canonical-append", "\"true\""),
            ];
            let expected = Got {
                app: "Paseo".into(),
                title: "Agent finished".into(),
                body: "All <b>done</b>".into(),
                actions: vec!["default".into(), "Show".into()],
                hints: hints
                    .map(|(name, value)| (name.into(), value.into()))
                    .into(),
            };
            assert_eq!(next(&gets), expected);
            assert_eq!(next(&told), Event::Clicked(NoticeId(0)));
            assert_eq!(board.clicked(NoticeId(0)), notice().opens);
            assert_eq!(next(&told), Event::Closed(NoticeId(0)));
        },
    );
}

#[test]
fn a_notice_can_go_without_a_click() {
    on_a_desktop(
        "a_notice_can_go_without_a_click",
        Does::Close,
        &[],
        |gets| {
            let (mut board, told) = board();
            assert_eq!(board.tell(notice()), Sent::Shown);
            // A desktop without buttons would show the click as one.
            assert_eq!(next(&gets).actions, Vec::<String>::new());
            assert_eq!(next(&told), Event::Closed(NoticeId(0)));
        },
    );
}

#[test]
fn it_says_why_the_desktop_shows_none() {
    on_a_desktop(
        "it_says_why_the_desktop_shows_none",
        Does::Refuse,
        &[],
        |_| {
            let (mut board, told) = board();
            assert_eq!(board.tell(notice()), Sent::Shown);
            let Event::Failed(NoticeId(0), why) = next(&told) else {
                panic!("it was shown");
            };
            assert!(why.contains("no room"), "{why}");
        },
    );
}
