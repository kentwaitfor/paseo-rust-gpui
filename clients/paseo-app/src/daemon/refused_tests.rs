//! A made-up daemon on this machine that wants another password.

use std::thread;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, AppContext, TestAppContext, VisualTestContext, WeakEntity};
use paseo_client::connection::State;
use paseo_hosts::{Password, Reached, ServerId};
use paseo_hosts_view::names;
use paseo_ui::names::Name;
use paseo_ui::shell::{AboutRefusal, RefusalWanted};
use tokio::runtime::Runtime;

use super::Daemons;
use super::finding_tests::{at, guarded_way};
use crate::Kept;

type Opened = (AnyWindowHandle, WeakEntity<Daemons>);

/// The app knows the daemon `one` at these ports, with a password that is not right.
fn know(app: &mut TestAppContext, ports: &[u16]) -> Kept {
    let kept = crate::tests::start(app);
    kept.hosts.update(app, |hosts, cx| {
        let keep = |hosts: &mut paseo_hosts::Registry, now: &str| {
            for port in ports {
                let reached = Reached {
                    server_id: ServerId::new("one").unwrap(),
                    label: None,
                    connection: at(*port),
                    password: Password::new("old"),
                };
                hosts.keep(reached, now);
            }
        };
        hosts.change(keep, cx);
    });
    kept
}

/// The connections are real, so it takes real time.
#[track_caller]
fn until(app: &mut TestAppContext, what: &str, is_so: impl Fn(&mut TestAppContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_so(app) {
        assert!(Instant::now() < deadline, "too late: {what}");
        app.executor().advance_clock(Duration::from_millis(50));
        app.run_until_parked();
        // Nobody else paints the next pictures of what comes or goes.
        for window in app.windows() {
            let _ = app.update_window(window, |_, window, _| window.refresh());
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn is_there(app: &TestAppContext, window: AnyWindowHandle, name: &Name) -> bool {
    let name: &'static str = name.as_str().to_owned().leak();
    let mut window = VisualTestContext::from_window(window, app);
    window.debug_bounds(name).is_some()
}

fn is_refused(app: &TestAppContext, (_, daemons): &Opened) -> bool {
    let one = ServerId::new("one").unwrap();
    let why = daemons.read_with(app, |daemons, _| daemons.refusals.why(&one).is_some());
    why.unwrap()
}

fn is_connected(app: &TestAppContext, (_, daemons): &Opened) -> bool {
    let state = daemons.read_with(app, |daemons, _| {
        let mut links = daemons.links.values();
        links.any(|link| link.client.status().state == State::Connected)
    });
    state.unwrap()
}

fn give(app: &mut TestAppContext, window: AnyWindowHandle, password: &str) {
    let mut window = VisualTestContext::from_window(window, app);
    window.simulate_keystrokes("secondary-a");
    window.simulate_input(password);
    window.simulate_keystrokes("enter");
}

#[test]
fn another_password_counts_in_every_window_and_on_every_way() {
    let network = Runtime::new().unwrap();
    let _guard = network.enter();
    let ways = [0; 2].map(|_| guarded_way(&network, "one", "new"));
    let mut app = TestAppContext::single();
    let kept = know(&mut app, &ways.each_ref().map(|way| way.port));
    let (first, second) = (
        crate::tests::open(&kept, &mut app),
        crate::tests::open(&kept, &mut app),
    );
    until(&mut app, "a refusal in both windows", |app| {
        is_refused(app, &first) && is_refused(app, &second)
    });
    assert!(!is_there(&app, first.0, &names::REFUSED));

    let shell = first.1.read_with(&app, |daemons, _| daemons.shell.clone());
    app.update_window(first.0, |_, _, cx| {
        let wanted = RefusalWanted {
            host: "one".into(),
            wish: AboutRefusal::Show,
        };
        shell.unwrap().update(cx, |_, cx| cx.emit(wanted)).unwrap();
    })
    .unwrap();
    until(&mut app, "the sheet", |app| {
        is_there(app, first.0, &names::HOST_PASSWORD)
    });
    // Let it take its place, so that its field has the keyboard.
    app.run_until_parked();
    give(&mut app, first.0, "wrong");
    until(&mut app, "that it is wrong", |app| {
        is_there(app, first.0, &names::HOST_PASSWORD_ERROR)
    });
    assert!(!is_connected(&app, &first) && !is_connected(&app, &second));

    let at = VisualTestContext::from_window(first.0, &app)
        .debug_bounds("host-password-input")
        .expect("the field");
    VisualTestContext::from_window(first.0, &app)
        .simulate_click(at.center(), gpui::Modifiers::default());
    give(&mut app, first.0, "new");
    until(&mut app, "both windows", |app| {
        is_connected(app, &first) && is_connected(app, &second)
    });
    until(&mut app, "no sheet", |app| {
        !is_there(app, first.0, &names::REFUSED)
    });
    kept.hosts.read_with(&app, |hosts, _| {
        let known = hosts.find("one").unwrap().password();
        assert_eq!(known, Password::new("new").as_ref());
    });
}
