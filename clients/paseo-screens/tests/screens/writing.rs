//! What people do between the box and the rest of the app, as Paseo's own tests in a browser do it.

use super::*;

use gpui::AppContext as _;
use paseo_client::chat::{Content, Reply};
use paseo_ui::pointer::Pointer;

use paseo_workspaces_view::new_workspace::names as fields;

use super::new_agents::NEW_AGENT;
use super::rewind::show_row;

const SECOND: Duration = Duration::from_secs(1);

/// Two agents in the open workspace, and a chat that is longer than the window.
fn with_long_chat(size: Size<Pixels>, pointer: Pointer) -> App {
    let device = Device {
        pointer,
        ..Device::forgetful()
    };
    let mut app = App::open_on(device, size);
    let none = json!({});
    app.tell(vec![agent("a", "one", &none), agent("b", "one", &none)]);
    if app.is_there(&shell::MENU_BUTTON) && !app.is_there(&row("one")) {
        app.driver.click(&shell::MENU_BUTTON);
        app.driver.wait(SECOND);
    }
    app.driver.click(&row("one"));
    app.driver.wait(SECOND);
    let reply = Reply {
        text: "A line\n\n".repeat(200),
        message_id: None,
    };
    show_row(&mut app, Content::Reply(reply));
    app.settle();
    app.asked.take();
    app
}

/// Shows something in place of all screens, as the settings are, or takes it away.
fn in_front(app: &mut App, is_there: bool) {
    app.driver.update(|window, cx| {
        let shell = window.root::<Shell>().flatten().expect("a shell");
        let nothing = cx.new(|_| gpui::Empty);
        shell.update(cx, |shell, cx| match is_there {
            true => shell.show_in_front(nothing.into(), window, cx),
            false => shell.leave_front(window, cx),
        });
    });
}

const SIDEBAR_KEY: &str = match Keyboard::NATIVE {
    Keyboard::Mac => "cmd-b",
    Keyboard::Other => "ctrl-b",
};
const TABLET: Size<Pixels> = size(px(1024.), px(768.));

#[test]
fn a_press_on_the_chat_gives_it_the_keys_for_pages() {
    let mut app = with_long_chat(WIDE, Pointer::Mouse);
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.type_text("Keep this");
    app.driver.click(&chat::CHAT);
    assert!(!app.driver.has_focus(&composer::TEXT));
    assert!(!app.is_there(&chat::TO_END));
    app.driver.press("pageup pageup");
    app.settle();
    assert!(app.is_there(&chat::TO_END));
    app.driver.press("pagedown pagedown pagedown");
    app.settle();
    assert!(!app.is_there(&chat::TO_END));
    assert_eq!(app.written(), "Keep this");

    // At the side, where nothing is written.
    app.driver.click(&composer::TEXT);
    let at = app.driver.find(&chat::CHAT).unwrap().origin + point(px(2.), px(40.));
    app.driver.click_at(at);
    assert!(!app.driver.has_focus(&composer::TEXT));
    app.driver.press("pageup pageup");
    app.settle();
    assert!(app.is_there(&chat::TO_END));

    // Who sends something sees the end of the chat.
    app.driver.click(&composer::TEXT);
    app.driver.press("enter");
    app.settle();
    assert!(!app.is_there(&chat::TO_END));
}

#[test]
fn a_finger_gets_no_keyboard_until_it_wants_one() {
    let mut app = with_long_chat(TABLET, Pointer::Finger);
    assert!(!app.driver.has_focus(&composer::TEXT));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Go");
    app.driver.click(&composer::SEND);
    assert_eq!(app.asked.take(), ["send a: Go"]);
    assert!(!app.driver.has_focus(&composer::TEXT));

    // Another tab and back.
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Keep this");
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    app.driver.click(&agent_tab("a"));
    app.driver.wait(SECOND);
    assert_eq!(app.written(), "Keep this");
    assert!(!app.driver.has_focus(&composer::TEXT));
}

#[test]
fn a_finger_gets_no_keyboard_back_with_the_chat() {
    let mut app = with_long_chat(TABLET, Pointer::Finger);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Keep this");
    in_front(&mut app, true);
    assert!(!app.is_there(&composer::TEXT));
    in_front(&mut app, false);
    assert_eq!(app.written(), "Keep this");
    assert!(!app.driver.has_focus(&composer::TEXT));
}

#[test]
fn the_sidebar_of_a_phone_leaves_the_box_as_it_is() {
    let mut app = with_long_chat(PHONE, Pointer::Finger);
    assert!(!app.driver.has_focus(&composer::TEXT));
    app.driver.click(&composer::TEXT);
    app.driver.press("a enter b enter c");
    app.driver.click(&composer::ENLARGE);
    // The keys, as those of a keyboard at a tablet, open the sidebar over it.
    app.driver.press(SIDEBAR_KEY);
    app.driver.wait(SECOND);
    assert!(app.is_there(&shell::SIDEBAR));
    app.driver.click(&row("one"));
    app.driver.wait(SECOND);
    assert!(!app.is_there(&shell::SIDEBAR));
    assert!(app.is_there(&composer::LARGE));
    assert_eq!(app.written(), "a\nb\nc");
}

#[test]
fn a_large_box_stays_large_while_another_tab_is_open() {
    let mut app = with_long_chat(PHONE, Pointer::Finger);
    app.driver.click(&composer::TEXT);
    app.driver.press("a enter b enter c");
    app.driver.click(&composer::ENLARGE);
    app.driver.resize(WIDE);
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    assert!(!app.is_there(&composer::LARGE));
    app.driver.click(&agent_tab("a"));
    assert!(app.is_there(&composer::LARGE));
    assert_eq!(app.written(), "a\nb\nc");
}

#[test]
fn a_new_agent_says_that_the_host_is_away() {
    let mut app = App::open(WIDE);
    let a = || vec![agent("a", "one", &json!({}))];
    app.tell(a());
    app.driver.click(&row("one"));
    app.tell_while(a(), false);
    app.driver.press(NEW_AGENT);
    app.driver.wait(SECOND);
    let model = |app: &mut App| app.driver.heard(&composer::MODEL).and_then(|own| own.label);
    let label = model(&mut app).unwrap_or_default();
    assert!(!label.contains("Loading"), "{label}");
    app.driver.type_text("hello");
    app.driver.press("enter");
    app.driver.wait(SECOND);
    let error = app.driver.heard(&composer::ERROR).and_then(|own| own.label);
    assert_eq!(error.as_deref(), Some("Host is not connected"));
    assert!(!app.is_there(&composer::SPINNER));
    app.tell(a());
    app.provide();
    assert_eq!(
        model(&mut app).as_deref(),
        Some("Select model (Select model)")
    );
    assert_eq!(app.written(), "hello");
}

#[test]
fn escape_in_the_settings_does_not_stop_the_agent() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    in_front(&mut app, true);
    app.driver.press("escape");
    assert!(app.asked.take().is_empty());
    in_front(&mut app, false);
    app.driver.press("escape");
    assert_eq!(app.asked.take(), ["stop a"]);
}

#[test]
fn a_message_that_could_not_wait_comes_back() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    app.asked.is_broken.set(true);
    app.driver.type_text("Later");
    app.driver.press("ctrl-enter");
    assert_eq!(app.asked.take(), ["queue a: Later"]);
    assert_eq!(app.written(), "Later");
    assert!(app.is_there(&composer::ERROR));
}

#[test]
fn a_file_dropped_on_the_page_for_a_new_workspace_goes_into_its_box() {
    let files = Files::new("page", &["config.json"]);
    let mut app = new_workspace::open_page(WIDE);
    app.driver.update(|window, cx| window.blur(cx));
    app.drop(files.paths(&["config.json"]));
    assert_eq!(app.asked.take(), ["keep config.json"]);
    assert!(app.is_there(&composer::TRAY));
    assert!(app.driver.has_focus(&composer::TEXT));
}

#[test]
fn a_box_is_locked_while_its_workspace_is_made() {
    let mut app = new_workspace::open_page(WIDE);
    app.driver.type_text("Go");
    app.pick_first_model();
    app.driver.click(&composer::CREATE);
    app.driver.click(&composer::TEXT);
    app.driver.type_text(" on");
    assert_eq!(app.written(), "Go");
    app.driver.click(&composer::ATTACH);
    assert!(!app.is_there(&composer::ATTACH_MENU));
    app.finish_order(Err(Failure::TimedOut("It took too long".into())));
    app.driver.click(&composer::TEXT);
    app.driver.type_text(" on");
    assert_eq!(app.written(), "Go on");
}

#[test]
fn commands_wait_for_a_project() {
    let mut app = new_workspace::open_page(WIDE);
    app.pick(&fields::PROJECT, &fields::NO_PROJECT);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("/");
    app.settle();
    assert!(app.is_there(&composer::COMPLETION));
    for own in ["/clear", "/exit"] {
        assert!(!app.is_there(&composer::completion(own)), "{own}");
    }
}

#[test]
fn the_sidebar_of_a_phone_is_over_the_commands() {
    let mut app = with_long_chat(PHONE, Pointer::Finger);
    app.driver.click(&composer::TEXT);
    app.driver.type_text("/ex");
    let exit = composer::completion("/exit");
    assert!(app.is_there(&exit));
    app.driver.press(SIDEBAR_KEY);
    app.driver.wait(SECOND);
    assert!(app.is_there(&shell::SIDEBAR));
    assert!(!app.is_there(&composer::COMPLETION));
    app.driver.press(SIDEBAR_KEY);
    app.driver.wait(SECOND);
    assert!(!app.is_there(&shell::SIDEBAR));
    assert!(app.is_there(&exit));
}
