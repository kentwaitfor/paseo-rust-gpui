//! The sandbox, and that Chromium contacts nobody by itself.

use std::collections::BTreeSet;
use std::fs;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use paseo_browser_link::{Ask, PageAsk, PageId, Tell};
use serde_json::Value;

use crate::program::{Program, folder, path, serve};

const PAGE: &str = "<!doctype html><title>Safe</title><p>Hello <input type=password>";

const ONE: PageId = PageId(1);

#[test]
fn nothing_switches_the_sandbox_off() {
    for switch in [
        "--no-sandbox",
        "--disable-seccomp-filter-sandbox",
        "--remote-debugging-port=0",
    ] {
        let ended = Command::new(path())
            .arg(folder())
            .arg(switch)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(ended.status.code(), Some(2), "{switch}");
        assert!(ended.stdout.is_empty());
    }
}

/// The value of a line in the status of a program.
#[cfg(target_os = "linux")]
fn status(program: u32, name: &str) -> String {
    let status = fs::read_to_string(format!("/proc/{program}/status")).unwrap();
    let line = status.lines().find(|line| line.starts_with(name)).unwrap();
    line[name.len()..].trim().to_owned()
}

#[cfg(target_os = "linux")]
#[test]
fn the_programs_with_pages_are_confined() {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    let mut with_pages = 0;
    for number in program.programs() {
        let threads = fs::read_dir(format!("/proc/{number}/task")).unwrap();
        let draws_pages = threads.flatten().any(|thread| {
            let name = fs::read_to_string(thread.path().join("comm")).unwrap_or_default();
            name.trim() == "Compositor"
        });
        if !draws_pages {
            continue;
        }
        with_pages += 1;
        assert_eq!(status(number, "Seccomp:"), "2", "no filter for its calls");
        assert_eq!(status(number, "NoNewPrivs:"), "1");
        // It has a number of its own inside, so it does not see the user's programs.
        assert!(status(number, "NSpid:").split_whitespace().count() > 1);
    }
    assert!(with_pages > 0, "no program with a page was found");
}

/// Chromium's own list says that only the program for the network runs without a sandbox on Linux. No page runs in it.
#[cfg(target_os = "linux")]
#[test]
fn no_other_helper_runs_without_a_sandbox() {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    let mut open = BTreeSet::new();
    // Some start only later.
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        for number in program.programs() {
            // It may have ended by now.
            let command = fs::read_to_string(format!("/proc/{number}/cmdline")).unwrap_or_default();
            let value = |name: &str| {
                let mut values = command.split('\0').filter_map(|one| one.strip_prefix(name));
                values.next().map(str::to_owned)
            };
            if value("--service-sandbox-type=").as_deref() == Some("none") {
                open.insert(value("--utility-sub-type=").unwrap_or_default());
            }
        }
        sleep(Duration::from_millis(100));
    }
    assert_eq!(open, ["network.mojom.NetworkService".to_owned()].into());
}

/// Whether the system keeps this program from an action, such as reading any file.
#[cfg(target_os = "macos")]
fn is_kept_from(program: u32, action: &std::ffi::CStr) -> bool {
    use std::ffi::{c_char, c_int};

    unsafe extern "C" {
        fn sandbox_check(program: c_int, action: *const c_char, kind: c_int, ...) -> c_int;
    }

    // SAFETY: the action is a string that ends with a zero, and this kind takes nothing more.
    unsafe { sandbox_check(program as c_int, action.as_ptr(), 0) == 1 }
}

#[cfg(target_os = "macos")]
#[test]
fn the_programs_of_chromium_are_confined() {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    let first = program.child.id();
    let mut kinds = BTreeSet::new();
    // Some start only later.
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        look_at_the_programs(&program, first, &mut kinds);
        sleep(Duration::from_millis(100));
    }
    assert!(kinds.contains("renderer"), "{kinds:?}");
    assert!(kinds.contains("gpu-process"), "{kinds:?}");
}

#[cfg(target_os = "macos")]
fn look_at_the_programs(program: &Program, first: u32, kinds: &mut BTreeSet<String>) {
    for number in program.programs() {
        let listed = Command::new("ps")
            .args(["-o", "command=", "-p", &number.to_string()])
            .output()
            .unwrap();
        let command = String::from_utf8_lossy(&listed.stdout);
        if command.trim().is_empty() {
            // It has ended by now.
            continue;
        }
        let Some((_, kind)) = command.split_once("--type=") else {
            assert_eq!(number, first, "of an unknown kind: {command:?}");
            continue;
        };
        kinds.insert(kind.split_whitespace().next().unwrap().to_owned());
        assert!(
            is_kept_from(number, c"file-write-data"),
            "it may write files: {command}"
        );
    }
}

/// A sandbox cannot be started inside of another one.
#[cfg(target_os = "macos")]
#[test]
fn it_says_so_where_there_is_no_sandbox() {
    let mut ended = Command::new("/usr/bin/sandbox-exec")
        .args([
            "-p",
            "(version 1)(allow default)(deny file-write* (subpath \"/usr\"))",
        ])
        .arg(path())
        .arg(folder())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let told = std::io::BufReader::new(ended.stdout.take().unwrap());
    let told: Vec<Tell> = paseo_browser_link::receive(told)
        .map(Result::unwrap)
        .collect();
    assert_eq!(told, [Tell::NoSandbox]);
    assert_eq!(ended.wait().unwrap().code(), Some(3));
}

/// Ubuntu allows a sandbox only to programs that a file in `/etc/apparmor.d` names.
#[cfg(target_os = "linux")]
#[test]
fn it_says_so_where_there_is_no_sandbox() {
    let rule = "/proc/sys/kernel/apparmor_restrict_unprivileged_userns";
    if fs::read_to_string(rule).is_ok_and(|value| value.trim() == "1") {
        let elsewhere = folder();
        for file in fs::read_dir(path().parent().unwrap()).unwrap().flatten() {
            let _ = std::os::unix::fs::symlink(file.path(), elsewhere.join(file.file_name()));
        }
        let copy = elsewhere.join("paseo-browser-host");
        fs::remove_file(&copy).unwrap();
        fs::copy(path(), &copy).unwrap();
        let mut program = Program::start_from(&copy, &[]);
        program.wait("the notice", |tell| {
            (*tell == Tell::NoSandbox).then_some(())
        });
        assert_eq!(program.child.wait().unwrap().code(), Some(3));
        fs::remove_dir_all(elsewhere).unwrap();
    } else {
        eprintln!("This system allows it to every program, so there is nothing to see.");
    }
}

#[test]
fn it_contacts_nobody_by_itself() {
    let log = folder().join("net.json");
    let mut program = Program::start(&["--net-log", log.to_str().unwrap()]);
    let port = serve(PAGE);
    program.open_fully(ONE, &format!("http://127.0.0.1:{port}/"));
    program.of(ONE, PageAsk::OpenTools);
    // Most of what Chromium asks for comes in the first seconds.
    sleep(Duration::from_secs(20));
    let programs = program.programs();
    program.ask(&Ask::Quit);
    program.is_gone(&programs);
    let said = fs::read_to_string(program.data.join("log")).unwrap();
    assert!(!said.contains("does not take the setting"), "{said}");

    let log: Value = serde_json::from_slice(&fs::read(&log).unwrap()).unwrap();
    let events = log["events"].as_array().unwrap();
    let mut asked: Vec<&str> = events
        .iter()
        .filter_map(|event| event["params"]["url"].as_str())
        .filter(|url| url.starts_with("http") || url.starts_with("ws"))
        .filter(|url| !url.starts_with(&format!("http://127.0.0.1:{port}/")))
        .collect();
    asked.sort_unstable();
    asked.dedup();
    // It cannot be kept from trying these, so they lead to where nobody listens.
    asked.retain(|url| !url.starts_with("http://127.0.0.1:9/"));
    assert_eq!(asked, [""; 0]);
    assert!(
        events.iter().any(|event| event["params"]["url"]
            .as_str()
            .is_some_and(|url| url.contains(&port.to_string()))),
        "the log has not even the page"
    );
}
