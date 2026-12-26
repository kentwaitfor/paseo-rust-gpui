//! The details about how full the context of an agent is.

use paseo_ui::theme::{FontSizes, set_font_sizes};

use super::*;

const NEXT_TAB: &str = if cfg!(target_os = "macos") {
    "cmd-shift-]"
} else {
    "alt-shift-]"
};
const TAB_BEFORE: &str = if cfg!(target_os = "macos") {
    "cmd-shift-["
} else {
    "alt-shift-["
};

/// Two agents, of which each has used another part of its context. The first one shows.
fn open() -> App {
    let of = |id: &str, used: i64| {
        let usage = json!({ "contextWindowUsedTokens": used, "contextWindowMaxTokens": 200_000 });
        agent(id, "one", &json!({ "lastUsage": usage }))
    };
    let mut app = App::open(WIDE);
    app.tell(vec![of("a", 50_000), of("b", 100_000)]);
    app.driver.click(&row("one"));
    for id in ["b", "a"] {
        app.driver.click(&agent_tab(id));
        app.load(id, Status::Ready, true);
    }
    app
}

fn has_details(app: &mut App) -> bool {
    app.settle();
    app.is_there(&composer::METER_DETAILS)
}

fn meter(app: &mut App) -> String {
    let heard = app.driver.heard(&composer::METER).expect("the meter");
    heard.label.unwrap_or_default()
}

#[test]
fn the_details_go_with_the_tab() {
    let mut app = open();
    assert_eq!(meter(&mut app), "Context window 25% used");
    app.driver.hover(&composer::METER);
    assert!(has_details(&mut app));
    // The mouse is on the details, and not on the meter of the other agent.
    app.driver.hover(&composer::METER_DETAILS);
    app.driver.press(NEXT_TAB);
    assert!(!has_details(&mut app));
    app.load("b", Status::Ready, true);
    assert_eq!(meter(&mut app), "Context window 50% used");
    app.driver.hover(&composer::METER);
    assert!(has_details(&mut app));
}

#[test]
fn details_that_were_about_to_go_are_not_there_when_the_user_returns() {
    let mut app = open();
    app.driver.hover(&composer::METER);
    assert!(has_details(&mut app));
    app.driver.move_mouse(point(px(900.), px(300.)));
    app.driver.wait(Duration::from_millis(50));
    assert!(app.is_there(&composer::METER_DETAILS));
    app.driver.press(NEXT_TAB);
    assert!(!has_details(&mut app));
    app.driver.press(TAB_BEFORE);
    app.load("a", Status::Ready, true);
    assert!(!has_details(&mut app));
}

/// Whoever gets to the meter with the keyboard sees them too.
#[test]
fn the_details_that_the_keyboard_opened_go_with_the_tab_and_with_escape() {
    let mut app = open();
    let reach = |app: &mut App| {
        for _ in 0..40 {
            if app.driver.has_focus(&composer::METER) {
                return;
            }
            app.driver.press("tab");
        }
        panic!("the keyboard does not get to the meter");
    };
    reach(&mut app);
    assert!(has_details(&mut app));
    app.driver.press(NEXT_TAB);
    assert!(!has_details(&mut app));
    app.driver.press(TAB_BEFORE);
    app.load("a", Status::Ready, true);
    assert!(!has_details(&mut app));
    reach(&mut app);
    assert!(has_details(&mut app));
    app.driver.press("escape");
    assert!(!has_details(&mut app));
    assert!(app.driver.has_focus(&composer::METER));
    app.driver.press("enter");
    assert!(has_details(&mut app));
    app.driver.press("escape");
    assert!(!has_details(&mut app));
}

#[test]
fn a_menu_is_wide_enough_for_the_largest_text() {
    let mut app = open();
    app.driver
        .update(|_, cx| set_font_sizes(FontSizes::new(21, 15, 12), cx));
    app.settle();
    app.driver.right_click(&agent_tab("a"));
    app.settle();
    let own = Subject::Agent("a".into());
    let item = list::tab_menu_item(&own, "copy-resume-command");
    let place = app.driver.find(&item).expect("the item");
    let text = app.driver.update(|window, _| {
        let text = "Copy resume command";
        let run = window.text_style().to_run(text.len());
        let shaped = window
            .text_system()
            .shape_line(text.into(), px(21.), &[run], None);
        shaped.width()
    });
    // Beside it are an icon and the usual space.
    assert!(place.size.width > text + px(40.), "{place:?} {text:?}");
}
