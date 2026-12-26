//! The sandbox, and that Chromium contacts nobody by itself.

use std::fs;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use paseo_browser_link::{Ask, PageId, Tell};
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
fn status(program: u32, name: &str) -> String {
    let status = fs::read_to_string(format!("/proc/{program}/status")).unwrap();
    let line = status.lines().find(|line| line.starts_with(name)).unwrap();
    line[name.len()..].trim().to_owned()
}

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

/// Ubuntu allows a sandbox only to programs that a file in `/etc/apparmor.d` names.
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
