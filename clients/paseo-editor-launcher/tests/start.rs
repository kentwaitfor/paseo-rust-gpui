//! Finds and starts a stand-in for an editor, which only writes down how it was started.
#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::Duration;

use paseo_editor_launcher::{Device, start};
use paseo_editors::{Launch, Request};

/// One test at a time. A program that starts in one can hold a script open that another just wrote, and
/// then the system does not run it.
static TURN: Mutex<()> = Mutex::new(());

/// A folder of a test, which is gone after it.
struct Folder(PathBuf, #[expect(dead_code)] MutexGuard<'static, ()>);

impl Folder {
    fn new(name: &str) -> Self {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let name = format!("paseo-editors-{}-{name}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(folder.join("bin")).unwrap();
        fs::create_dir_all(folder.join("a project")).unwrap();
        fs::write(folder.join("a project/main.rs"), "").unwrap();
        Self(folder, turn)
    }

    fn at(&self, path: &str) -> String {
        self.0.join(path).to_str().unwrap().into()
    }

    fn program(&self, name: &str, script: &str) {
        let program = self.0.join("bin").join(name);
        fs::write(&program, format!("#!/bin/sh\n{script}")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// The only programs are those of the test.
    fn device(&self) -> Device {
        let variables = [
            ("PATH", self.at("bin")),
            ("HOME", self.at("home")),
            ("OUT", self.at("out")),
            ("PASEO_SUPERVISED", "1".into()),
        ];
        let variables = variables.map(|(name, value)| (name.to_owned(), value));
        Device::with(variables.into())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait_for(path: &str) -> String {
    for _ in 0..1000 {
        if Path::new(path).exists() {
            return fs::read_to_string(path).unwrap();
        }
        sleep(Duration::from_millis(10));
    }
    panic!("{path} never came");
}

/// Only its own variables, and it's whole at once.
const WRITES: &str = r#"
/bin/cat > "$OUT.part"
printf '%s\n' "$@" "supervised=$PASEO_SUPERVISED" "group=$(/bin/ps -o pgid= -p $$ | /usr/bin/tr -d ' ')" "own=$$" >> "$OUT.part"
/bin/mv "$OUT.part" "$OUT"
"#;

#[test]
fn an_editor_starts_with_the_file_and_the_line() {
    let folder = Folder::new("starts");
    folder.program("kiro", WRITES);
    let device = folder.device();
    let ids = |workspace| {
        let offers = device.offered(workspace).unwrap();
        offers.iter().map(|offer| offer.id).collect::<Vec<_>>()
    };
    assert!(ids(None).contains(&"kiro"));
    assert!(ids(Some(&folder.at("a project"))).contains(&"kiro"));

    let request = Request {
        workspace: folder.at("a project"),
        file: Some(folder.at("a project/main.rs")),
        line: 7.try_into().ok(),
        column: None,
    };
    let Ok(Launch::Start {
        command,
        arguments,
        environment,
    }) = device.launch("kiro", &request)
    else {
        panic!("it opens in some other way");
    };
    assert_eq!(command, folder.at("bin/kiro"));
    start(&command, &arguments, &environment).unwrap();
    let written = wait_for(&folder.at("out"));
    let lines: Vec<_> = written.lines().collect();
    let place = format!("{}:7", folder.at("a project/main.rs"));
    let expected = ["ide", &*request.workspace, "--goto", &place, "supervised="];
    assert_eq!(lines[..5], expected);
    // It leads a group of its own.
    let value = |line: &str| line.split_once('=').unwrap().1.to_owned();
    assert_eq!(value(lines[5]), value(lines[6]));
}

#[test]
fn a_program_that_does_not_run_says_why() {
    let folder = Folder::new("fails");
    let failed = start(&folder.at("bin/none"), &[], &BTreeMap::new());
    assert_eq!(failed.unwrap_err().kind(), std::io::ErrorKind::NotFound);
    fs::write(folder.0.join("bin/text"), "").unwrap();
    let failed = start(&folder.at("bin/text"), &[], &BTreeMap::new());
    let kind = failed.unwrap_err().kind();
    assert_eq!(kind, std::io::ErrorKind::PermissionDenied);
}

#[test]
fn nothing_is_left_of_a_program_that_ended() {
    let folder = Folder::new("ends");
    folder.program(
        "ends",
        "echo $$ > \"$OUT.part\"; /bin/mv \"$OUT.part\" \"$OUT\"",
    );
    let environment = BTreeMap::from([("OUT".to_owned(), folder.at("out"))]);
    start(&folder.at("bin/ends"), &[], &environment).unwrap();
    let id = wait_for(&folder.at("out"));
    for _ in 0..1000 {
        let known = Command::new("ps").args(["-p", id.trim()]).output();
        if !known.unwrap().status.success() {
            return;
        }
        sleep(Duration::from_millis(10));
    }
    panic!("the system still knows it");
}

#[test]
fn the_disk_tells_files_from_folders() {
    let folder = Folder::new("lists");
    let device = folder.device();
    // Nothing there is for Xcode, and a folder that is missing is no reason to offer nothing.
    for workspace in ["a project", "gone"] {
        device.offered(Some(&folder.at(workspace))).unwrap();
    }
    let request = |workspace| Request {
        workspace,
        file: None,
        line: None,
        column: None,
    };
    let gone = device.launch("kiro", &request(folder.at("gone")));
    let expected = format!("Path does not exist: {}", folder.at("gone"));
    assert_eq!(gone.unwrap_err().to_string(), expected);
    let opened = device.open_by_default("~/../a project/main.rs");
    assert_eq!(
        opened.unwrap(),
        Launch::Open(folder.at("a project/main.rs"))
    );
}
