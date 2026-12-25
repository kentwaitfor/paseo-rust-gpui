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
