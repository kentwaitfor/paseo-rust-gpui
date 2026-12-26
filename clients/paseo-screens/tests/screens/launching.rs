//! A new workspace that starts with a terminal.

use paseo_workspaces_view::new_workspace::names as fields;

use super::new_workspace::{open_page, told};
use super::*;

/// One takes a prompt, the other starts as it is.
fn with_programs() -> Told {
    let mine = [
        json!({ "id": "asks", "name": "Helper", "command": "help-me", "args": ["-p", "{{{prompt}}}"] }),
        json!({ "id": "bare", "name": "Watcher", "command": "top", "args": ["-d", "1"] }),
    ];
    Told {
        profiles: Profile::all(Some(&mine.map(from))),
        ..told()
    }
}

fn open(size: Size<Pixels>) -> App {
    let mut app = open_page(size);
    app.follow(with_programs());
    app.asked.take();
    app
}

fn choose(app: &mut App, name: &Name) {
    app.pick(&fields::LAUNCH, name);
}

/// The daemon has the workspace, and is asked for the terminal.
fn make(app: &mut App) {
    app.make("two");
    app.finish_order(Ok(None));
    app.driver.wait(Duration::ZERO);
}

fn launched(app: &App) -> Vec<String> {
    let mut told = app.asked.take();
    told.retain(|told| told.starts_with("create") || told.starts_with("type"));
    told
}

/// Whether the menu has a check there.
fn is_chosen(app: &mut App, name: &Name) -> bool {
    app.driver.click(&fields::LAUNCH);
    app.driver.wait(Duration::from_millis(300));
    let heard = app.driver.heard(name).expect("a row");
    app.driver.press("escape");
    app.driver.wait(Duration::from_millis(300));
    heard.is_selected || heard.is_on == Some(true)
}

#[test]
fn what_is_written_for_a_chat_does_not_go_to_a_terminal() {
    let mut app = open(WIDE);
    app.driver.type_text("for the chat");
    choose(&mut app, &fields::SHELL);
    assert_eq!(app.written(), "");
    assert!(!app.is_there(&composer::ATTACH));
    assert!(!app.is_there(&composer::MODEL));
    assert!(!app.is_there(&composer::CREATE));
    assert!(app.is_there(&composer::LAUNCH));
    // The caret is in the box already.
    app.driver.type_text("ls");
    assert_eq!(app.written(), "ls");
    choose(&mut app, &fields::CHAT);
    assert_eq!(app.written(), "for the chat");
    assert!(app.is_there(&composer::ATTACH));
    choose(&mut app, &fields::launch("asks"));
    assert_eq!(app.written(), "ls");
}

#[test]
fn a_program_starts_with_the_prompt() {
    let mut app = open(WIDE);
    assert!(is_chosen(&mut app, &fields::CHAT));
    choose(&mut app, &fields::launch("asks"));
    assert!(is_chosen(&mut app, &fields::launch("asks")));
    assert!(!is_chosen(&mut app, &fields::CHAT));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("fix it");
    app.driver.press("enter");
    assert_eq!(app.first_message(), None);
    assert!(launched(&app).is_empty(), "the workspace comes first");
    make(&mut app);
    assert_eq!(launched(&app), ["create in two: Helper, help-me -p fix it"]);
    assert!(app.is_there(&names::NEW_WORKSPACE));
    app.driver.wait(WHILE);
    assert!(!app.is_there(&names::NEW_WORKSPACE));
    assert!(app.is_there(&terminal("new")));
}

#[test]
fn a_program_that_takes_no_prompt_shows_its_command() {
    let mut app = open(WIDE);
    choose(&mut app, &fields::launch("bare"));
    assert!(!app.is_there(&composer::TEXT));
    let fixed = app.driver.heard(&composer::FIXED).expect("a command");
    assert_eq!(fixed.label.as_deref(), Some("top -d 1"));
    app.driver.click(&composer::LAUNCH);
    make(&mut app);
    assert_eq!(launched(&app), ["create in two: Watcher, top -d 1"]);
}

#[test]
fn a_command_is_typed_into_the_shell() {
    let mut app = open(WIDE);
    choose(&mut app, &fields::SHELL);
    app.driver.type_text("  ls -l ");
    app.driver.press("enter");
    make(&mut app);
    app.driver.wait(WHILE);
    let told = launched(&app);
    assert_eq!(told[..2], ["create in two", "type new ls -l\r"]);
}

#[test]
fn a_shell_can_start_with_nothing() {
    let mut app = open(WIDE);
    choose(&mut app, &fields::SHELL);
    app.driver.click(&composer::LAUNCH);
    make(&mut app);
    app.driver.wait(WHILE);
    assert_eq!(launched(&app), ["create in two"]);
    assert!(app.is_there(&terminal("new")));
}

#[test]
fn a_choice_is_kept_once_it_is_used() {
    let kept = Rc::new(Memory::default());
    let open = || {
        let mut app = App::open_again(WIDE, &kept);
        app.follow(with_programs());
        app.provide();
        app
    };
    let mut app = open();
    choose(&mut app, &fields::launch("bare"));
    let mut app = open();
    assert!(app.is_there(&composer::CREATE), "it was only looked at");
    choose(&mut app, &fields::launch("bare"));
    app.driver.click(&composer::LAUNCH);

    let mut app = open();
    assert!(app.is_there(&composer::FIXED));
    // The user has removed the profile.
    app.follow(Told {
        profiles: vec![],
        ..told()
    });
    assert!(app.is_there(&composer::CREATE));
    app.follow(with_programs());
    choose(&mut app, &fields::CHAT);
    app.driver.click(&composer::CREATE);
    let mut app = open();
    assert!(app.is_there(&composer::CREATE), "also a chat is kept");
}

#[test]
fn a_terminal_that_fails_is_tried_again_in_the_same_workspace() {
    let mut app = open(WIDE);
    choose(&mut app, &fields::launch("asks"));
    app.driver.type_text("fix it");
    app.asked.refuses.replace(Some("no such program".into()));
    app.driver.press("enter");
    make(&mut app);
    app.driver.wait(WHILE);
    app.driver.wait(Duration::ZERO);
    assert!(app.is_there(&names::NEW_WORKSPACE));
    assert!(app.is_there(&composer::ERROR));
    assert_eq!(app.written(), "fix it");
    assert!(!app.is_there(&TOAST));

    app.asked.refuses.take();
    app.asked.take();
    app.asked.page.was_ordered();
    app.driver.click(&composer::LAUNCH);
    app.driver.wait(Duration::ZERO);
    assert!(!app.asked.page.was_ordered(), "it is there already");
    assert_eq!(launched(&app), ["create in two: Helper, help-me -p fix it"]);
    app.driver.wait(WHILE);
    assert!(app.is_there(&terminal("new")));
}

#[test]
fn who_leaves_the_page_still_gets_the_terminal() {
    let mut app = open(WIDE);
    choose(&mut app, &fields::SHELL);
    app.driver.click(&composer::LAUNCH);
    app.driver.click(&row("one"));
    make(&mut app);
    app.driver.wait(WHILE);
    assert!(launched(&app).contains(&"create in two".into()));
    assert!(app.is_there(&agent_tab("a")), "they stay where they are");
}

#[test]
fn who_has_left_hears_of_a_failure() {
    let mut app = open(WIDE);
    choose(&mut app, &fields::SHELL);
    app.driver.click(&composer::LAUNCH);
    app.driver.click(&row("one"));
    app.finish_order(Err(Failure::TimedOut("It took too long".into())));
    assert!(app.said().contains("It took too long"));
}

#[test]
fn the_profiles_open_in_the_settings() {
    let mut app = open(WIDE);
    let heard = Rc::new(Cell::new(false));
    let own = heard.clone();
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("the shell");
        cx.subscribe(&shell, move |_, asked, _| {
            own.set(own.get() || matches!(asked, paseo_ui::shell::Asked::TerminalProfiles));
        })
        .detach();
    });
    choose(&mut app, &fields::MANAGE_PROFILES);
    assert!(heard.get());
    assert!(app.is_there(&composer::CREATE));
}

/// Measured in the original.
#[test]
fn the_choice_has_its_place() {
    let mut app = open(size(px(1000.), px(800.)));
    let row = app.driver.find(&fields::FIELDS).unwrap();
    let own = app.driver.find(&composer::BOX).unwrap();
    let field = app.driver.find(&fields::LAUNCH).unwrap();
    assert_eq!(field.size.height, px(28.));
    assert_eq!(field.top(), row.top());
    assert_eq!(field.right(), own.right());
    app.driver.click(&fields::LAUNCH);
    app.driver.wait(Duration::from_millis(300));
    let menu = app.driver.find(&fields::LAUNCHES).unwrap();
    assert_eq!(menu.origin - own.origin, point(px(390.), px(-8.)));
    assert_eq!(menu.size, size(px(260.), px(185.)));
    app.driver.click(&fields::launch("bare"));
    app.driver.wait(Duration::from_millis(300));
    let button = app.driver.find(&composer::LAUNCH).unwrap();
    assert_eq!(button.right() - own.right(), px(-11.));
    assert_eq!(
        (button.top() - own.top(), button.size.height),
        (px(75.), px(28.))
    );
    let fixed = app.driver.find(&composer::FIXED).unwrap();
    assert_eq!(fixed.origin - own.origin, point(px(17.), px(17.)));
    assert_eq!(fixed.size, size(px(614.), px(46.)));

    // On a phone it has a row of its own, as wide as the others.
    let mut app = open(PHONE);
    let field = app.driver.find(&fields::LAUNCH).unwrap();
    assert_eq!(field.size, size(px(358.), px(56.)));
    assert_eq!(field.origin, point(px(16.), px(572.)));
}

#[test]
fn a_phone_enlarges_only_what_can_be_written() {
    let mut app = open(PHONE);
    choose(&mut app, &fields::launch("asks"));
    app.driver.click(&composer::TEXT);
    app.driver.press("shift-enter shift-enter shift-enter");
    assert!(app.is_there(&composer::ENLARGE));
    choose(&mut app, &fields::launch("bare"));
    assert!(!app.is_there(&composer::ENLARGE));
    choose(&mut app, &fields::launch("asks"));
    app.driver.click(&composer::ENLARGE);
    assert!(app.is_there(&composer::LARGE));
    assert!(app.is_there(&composer::LAUNCH));
    assert!(!app.is_there(&shell::HEADER));
}
