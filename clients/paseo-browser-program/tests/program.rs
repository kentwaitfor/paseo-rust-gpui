//! Talks to a small script in the place of Chromium's program. The nightly run has the real one: see `real.rs`.
#![cfg(unix)]

use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_channel::Receiver;
use paseo_browser::{Engine, Picture, Told};
use paseo_browser_link::{Ask, Buffer, Tell};
use paseo_browser_program::Program;

/// While a file is still open for writing in a program that starts, nobody can run it. So only one starts at a time.
static STARTS: Mutex<()> = Mutex::new(());

/// Starts a program that does what the script says, in an empty folder of its own.
fn start(name: &str, text: &str) -> (Program, Receiver<Told>, PathBuf) {
    let folder =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
    let _alone = STARTS.lock().unwrap();
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("program");
    fs::write(&path, format!("#!/bin/sh\n{text}")).unwrap();
    fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    let (program, told) = Program::start(&path, &folder).unwrap();
    (program, told, folder)
}

#[test]
fn a_program_that_is_not_there_is_an_error() {
    let nowhere = Path::new(env!("CARGO_TARGET_TMPDIR")).join("nothing here");
    let _alone = STARTS.lock().unwrap();
    assert!(Program::start(&nowhere, &nowhere).is_err());
}

#[test]
fn it_understands_what_the_program_tells() {
    let text = r#"echo '{"type":"ready","version":"1"}'; echo noise; echo '{"type":"noSandbox"}'"#;
    let (_program, told, _) = start("tells", text);
    assert!(
        matches!(told.recv_blocking(), Ok(Told::Said(Tell::Ready { version })) if version == "1")
    );
    assert!(matches!(
        told.recv_blocking(),
        Ok(Told::Said(Tell::NoSandbox))
    ));
    assert!(told.recv_blocking().is_err(), "it is gone");
}

#[test]
fn it_reads_pictures_and_leaves_no_files() {
    let text = r#"printf 'abcdefgh' > "$1/one"; printf '12345678' > "$1/two"
echo '{"type":"page","page":3,"tell":{"type":"buffers","memory":{"type":"files","files":["'$1'/one","'$1'/two"]},"widthPixels":2,"heightPixels":1}}'
read end"#;
    let (_program, told, folder) = start("pictures", text);
    let Ok(Told::Pictures(page, pictures)) = told.recv_blocking() else {
        panic!("no pictures")
    };
    assert_eq!((page.0, pictures.pixels()), (3, (2, 1)));
    let read = |index| match pictures.read(Buffer { set: 0, index })? {
        Picture::Pixels(pixels) => Some(pixels),
        Picture::OnChip(_) => None,
    };
    assert_eq!(read(1).as_deref(), Some(&b"12345678"[..]));
    assert_eq!(read(0).as_deref(), Some(&b"abcdefgh"[..]));
    assert_eq!(read(2), None);
    assert!(!folder.join("one").exists() && !folder.join("two").exists());
}

#[test]
fn it_is_asked_to_quit_when_nobody_needs_it() {
    let (mut program, told, folder) = start(
        "quits",
        r#"while read line; do echo "$line" >> "$1/asked"; done; touch "$1/left""#,
    );
    program.ask(&Ask::Quit);
    drop(program);
    let end = Instant::now() + Duration::from_secs(20);
    while !folder.join("left").exists() {
        assert!(Instant::now() < end, "it did not leave");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        fs::read_to_string(folder.join("asked"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    assert!(told.recv_blocking().is_err());
}
