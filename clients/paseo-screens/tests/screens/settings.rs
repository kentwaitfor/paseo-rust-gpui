//! The screens while the settings are in front of them.

use super::*;

use gpui::AppContext as _;

#[test]
fn escape_in_the_settings_leaves_the_agent_alone() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        let settings = cx.new(|_| gpui::Empty);
        shell.update(cx, |shell, cx| {
            shell.show_in_front(settings.into(), window, cx);
        });
    });
    app.driver.press("escape");
    assert!(app.asked.take().is_empty());

    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        shell.update(cx, |shell, cx| shell.leave_front(window, cx));
    });
    app.driver.press("escape");
    assert_eq!(app.asked.take(), ["stop a"]);
}

/// As the settings open, over whatever is there.
fn open_settings(app: &mut App) {
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        let settings = cx.new(|_| gpui::Empty);
        shell.update(cx, |shell, cx| {
            shell.show_in_front(settings.into(), window, cx);
        });
    });
    app.driver.wait(Duration::from_millis(300));
}

fn leave_settings(app: &mut App) {
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        shell.update(cx, |shell, cx| shell.leave_front(window, cx));
    });
    app.driver.wait(Duration::from_millis(300));
}

#[test]
fn the_list_of_models_is_closed_after_the_settings() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    app.provide();
    let first = composer::model("mock", "small");
    app.driver.click(&composer::MODEL);
    app.driver.wait(Duration::from_millis(300));
    assert!(app.is_there(&first));
    open_settings(&mut app);
    assert!(!app.is_there(&first));
    leave_settings(&mut app);
    assert!(app.is_there(&composer::MODEL));
    assert!(!app.is_there(&first), "it stays closed");
    app.driver.click(&composer::MODEL);
    app.driver.wait(Duration::from_millis(300));
    assert!(app.is_there(&first));
}
