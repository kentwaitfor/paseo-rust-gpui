//! Two starts that meet in a made-up folder.
#![cfg(unix)]

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, thread};

use paseo_second_start::{First, Launch, Turn, start};

const LONG: Duration = Duration::from_secs(20);
const SHORT: Duration = Duration::from_millis(200);

/// Goes away with its test.
struct Home(PathBuf);

impl Home {
    /// The path is short, because that of a socket has to be.
    fn new(name: &str) -> Self {
        let home = PathBuf::from("/tmp").join(format!("paseo-2-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        Self(home)
    }

    fn start(&self, launch: &Launch) -> Turn {
        start(&self.0, launch, LONG).expect("a turn")
    }

    fn first(&self) -> First {
        match self.start(&Launch::default()) {
            Turn::First(first) => first,
            Turn::HandedOver => panic!("there is no other one"),
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn with(folder: &Path) -> Launch {
    Launch::read([OsString::from(folder)])
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path)
        .expect("it is there")
        .permissions()
        .mode()
        & 0o777
}

#[test]
fn the_running_app_hears_of_every_later_start() {
    let home = Home::new("later");
    let first = home.first();
    let project = home.0.join("a project");
    fs::create_dir(&project).expect("a folder");
    let starts = [with(&project), Launch::default(), with(&project)];
    thread::scope(|scope| {
        let heard = scope.spawn(|| [(); 3].map(|()| first.next().expect("a start")));
        for launch in &starts {
            assert!(matches!(home.start(launch), Turn::HandedOver));
        }
        assert_eq!(heard.join().expect("no panic"), starts);
    });
    assert_eq!(starts[0].folder(), Some(&*project));
}

/// Linux takes any bytes in a name. macOS has only names that are text.
#[cfg(target_os = "linux")]
#[test]
fn a_name_may_be_no_text() {
    let home = Home::new("bytes");
    let first = home.first();
    let project = home
        .0
        .join(<std::ffi::OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"\xff\n"));
    fs::create_dir(&project).expect("a folder");
    thread::scope(|scope| {
        let heard = scope.spawn(|| first.next().expect("a start"));
        assert!(matches!(home.start(&with(&project)), Turn::HandedOver));
        assert_eq!(heard.join().expect("no panic").folder(), Some(&*project));
    });
}

#[test]
fn what_an_ended_app_left_is_not_in_the_way() {
    let home = Home::new("left");
    drop(home.first());
    assert!(home.0.join("app.sock").exists(), "it is left over");
    let _first = home.first();
}

#[test]
fn an_app_that_ends_meanwhile_makes_room() {
    let home = Home::new("ends");
    let first = home.first();
    // It no longer hears anybody.
    fs::remove_file(home.0.join("app.sock")).expect("a socket");
    thread::scope(|scope| {
        scope.spawn(move || {
            thread::sleep(SHORT);
            drop(first);
        });
        let _first = home.first();
    });
}

#[test]
fn an_app_that_does_not_answer_is_left_alone() {
    let home = Home::new("silent");
    let _first = home.first();
    let socket = home.0.join("app.sock");
    fs::remove_file(&socket).expect("a socket");
    let other = start(&home.0, &Launch::default(), SHORT);
    assert!(other.is_err());

    // Something else listens there.
    let listener = UnixListener::bind(&socket).expect("a socket");
    thread::spawn(move || {
        for stream in listener.incoming() {
            let _ = stream.and_then(|mut stream| stream.write_all(b"hello\n"));
        }
    });
    assert!(start(&home.0, &Launch::default(), SHORT).is_err());
}

#[test]
fn strangers_are_not_heard() {
    let home = Home::new("others");
    let first = home.first();
    thread::scope(|scope| {
        let heard = scope.spawn(|| first.next().expect("a start"));
        let mut stranger = UnixStream::connect(home.0.join("app.sock")).expect("a socket");
        stranger.write_all(b"/tmp").expect("it is open");
        stranger
            .shutdown(std::net::Shutdown::Write)
            .expect("it is open");
        let mut answer = Vec::new();
        let _ = stranger.read_to_end(&mut answer);
        assert!(answer.is_empty());
        let real = home.start(&Launch::default());
        assert!(matches!(real, Turn::HandedOver));
        assert_eq!(heard.join().expect("no panic"), Launch::default());
    });
}

#[test]
fn a_folder_that_is_gone_opens_only_a_window() {
    let home = Home::new("gone");
    let first = home.first();
    let project = home.0.join("project");
    fs::create_dir(&project).expect("a folder");
    let launch = with(&project);
    fs::remove_dir(&project).expect("it is there");
    thread::scope(|scope| {
        let heard = scope.spawn(|| first.next().expect("a start"));
        assert!(matches!(home.start(&launch), Turn::HandedOver));
        assert_eq!(heard.join().expect("no panic"), Launch::default());
    });
}

#[test]
fn apps_with_other_folders_do_not_meet() {
    let (one, two) = (Home::new("one"), Home::new("two"));
    let _firsts = (one.first(), two.first());
}

#[test]
fn nobody_else_can_get_in() {
    let home = Home::new("mode");
    let _first = home.first();
    assert_eq!(mode(&home.0), 0o700);
    assert_eq!(mode(&home.0.join("app.lock")), 0o600);
    assert_eq!(mode(&home.0.join("app.sock")), 0o600);
}
