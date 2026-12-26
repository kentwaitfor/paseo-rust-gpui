//! Short messages, used without a window. Places are the original's, whose sizes follow from its styles.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Pixels, Size, point, px, size};
use paseo_ui::driver::{Driver, Heard};
use paseo_ui::names::{Name, SIDEBAR, SIDEBAR_SETTINGS};
use paseo_ui::shell::Shell;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::Preference;
use paseo_ui::toast::{self, Bar, BarEvent, Button, Gone, Id, ROOM, TOAST, Toast, Use};
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const UNDO: Name = Name::new("undo");

fn millis(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

fn open(window: Size<Pixels>, has_tabs: bool) -> Driver {
    Driver::open(window, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell.start(cx);
        shell.show_tabs(has_tabs, cx);
        shell
    })
}

fn show(driver: &mut Driver, toast: Toast) -> Id {
    driver.update(|_, cx| toast::show(toast, cx))
}

fn text(driver: &mut Driver) -> Option<String> {
    let Heard { role, label, .. } = driver.heard(&TOAST)?;
    assert_eq!(role, "Alert");
    label
}

/// Pictures come one after another, so what moves has time for it.
fn settle(driver: &mut Driver) {
    for _ in 0..12 {
        driver.wait(millis(16));
    }
}

#[test]
fn it_goes_when_its_time_is_over() {
    let mut driver = open(DESKTOP, false);
    show(&mut driver, Toast::copied(None));
    driver.wait(millis(2190));
    assert_eq!(text(&mut driver).as_deref(), Some("Copied"));
    driver.wait(millis(10));
    // It fades first.
    assert!(driver.find(&TOAST).is_some());
    settle(&mut driver);
    assert_eq!(text(&mut driver), None);

    show(&mut driver, Toast::error("No"));
    driver.wait(millis(3190));
    assert!(driver.find(&TOAST).is_some());
    driver.wait(millis(10));
    settle(&mut driver);
    assert!(driver.find(&TOAST).is_none());
}

#[test]
fn a_new_one_takes_the_place_of_the_old_one() {
    let mut driver = open(DESKTOP, false);
    let heard = Rc::new(RefCell::new(vec![]));
    let toast = |text: &'static str| {
        let heard = heard.clone();
        Toast::new(text).when_gone(move |gone, _| heard.borrow_mut().push((text, gone)))
    };
    let first = show(&mut driver, toast("first"));
    driver.wait(millis(2000));
    let second = show(&mut driver, toast("second"));
    assert_eq!(*heard.borrow(), [("first", Gone::Replaced)]);
    // Neither the time of the first one nor its owner takes the second one away.
    driver.wait(millis(1000));
    driver.update(|_, cx| toast::dismiss(first, cx));
    assert_eq!(text(&mut driver).as_deref(), Some("second"));
    driver.update(|_, cx| toast::dismiss(second, cx));
    driver.update(|_, cx| toast::dismiss(second, cx));
    let all = [("first", Gone::Replaced), ("second", Gone::Dismissed)];
    assert_eq!(*heard.borrow(), all);

    // One that comes while another one fades is there again.
    driver.wait(millis(16));
    show(&mut driver, toast("third"));
    settle(&mut driver);
    assert_eq!(text(&mut driver).as_deref(), Some("third"));
    assert_eq!(*heard.borrow(), all);
    show(&mut driver, Toast::new(" "));
    assert_eq!(text(&mut driver).as_deref(), Some("third"));
}

#[test]
fn it_stays_while_the_mouse_is_on_it() {
    let mut driver = open(DESKTOP, false);
    show(&mut driver, Toast::new("Read me"));
    driver.wait(millis(1200));
    driver.hover(&TOAST);
    driver.wait(millis(60_000));
    assert!(driver.find(&TOAST).is_some());
    driver.move_mouse(point(px(600.), px(700.)));
    // It has the rest of its time.
    driver.wait(millis(990));
    assert!(driver.find(&TOAST).is_some());
    driver.wait(millis(10));
    settle(&mut driver);
    assert!(driver.find(&TOAST).is_none());
}

#[test]
fn its_button_works_until_it_goes() {
    let mut driver = open(DESKTOP, false);
    let count = Rc::new(RefCell::new(0));
    let presses = count.clone();
    let undo = Button::new(UNDO, "Undo", move |id, _, cx| {
        *presses.borrow_mut() += 1;
        toast::dismiss(id, cx);
    });
    let toast = Toast::new("Agent archived").button(undo).stays_on();
    show(&mut driver, toast);
    driver.wait(millis(60_000));
    driver.click(&UNDO);
    assert_eq!(*count.borrow(), 1);
    driver.click(&UNDO);
    assert_eq!(*count.borrow(), 1);
    settle(&mut driver);
    assert!(driver.find(&TOAST).is_none());
}

#[test]
fn it_can_have_two_buttons() {
    const EDIT: Name = Name::new("edit");
    let mut driver = open(DESKTOP, false);
    let pressed = Rc::new(RefCell::new(Vec::new()));
    let button = |name: Name| {
        let (pressed, own) = (pressed.clone(), name.clone());
        Button::new(name, "Do it", move |_, _, _| {
            pressed.borrow_mut().push(own.clone());
        })
    };
    let text = "Saved a profile with a name ".repeat(9);
    let toast = Toast::success(text).button(button(EDIT));
    show(&mut driver, toast.button(button(UNDO).outlined()));
    settle(&mut driver);
    let (card, edit) = (driver.find(&TOAST).unwrap(), driver.find(&EDIT).unwrap());
    let undo = driver.find(&UNDO).unwrap();
    // The text is cut off instead of the buttons.
    assert_eq!(card.size, size(px(480.), px(28. + 2. * 9.)));
    assert_eq!(undo.left() - edit.right(), px(6.));
    assert_eq!(card.right() - undo.right(), px(13.));
    driver.click(&EDIT);
    driver.click(&UNDO);
    assert_eq!(*pressed.borrow(), [EDIT, UNDO]);
}

#[test]
fn it_is_below_the_header_in_the_middle() {
    let place = |window, has_tabs| {
        let mut driver = open(window, has_tabs);
        show(&mut driver, Toast::new("Hello").stays_on());
        settle(&mut driver);
        let found = driver.find(&TOAST).unwrap();
        (f32::from(found.top()), f32::from(found.center().x))
    };
    assert_eq!(place(PHONE, false), (72., 195.));
    assert_eq!(place(PHONE, true), (72., 195.));
    assert_eq!(place(DESKTOP, false), (44., 600.));
    // There it is in the middle of what is beside the sidebar.
    assert_eq!(place(DESKTOP, true), (86., 320. + 440.));
}

#[test]
fn a_long_one_has_several_lines() {
    for (window, most) in [(DESKTOP, 480.), (PHONE, 0.92 * (390. - 32.))] {
        let mut driver = open(window, false);
        show(&mut driver, Toast::warning("word ".repeat(60)));
        settle(&mut driver);
        let found = driver.find(&TOAST).unwrap();
        assert!((f32::from(found.size.width) - most).abs() < 1., "{found:?}");
        assert!(found.size.height > px(60.), "{found:?}");
    }
}

#[test]
fn one_of_the_list_is_at_the_end_of_the_sidebar() {
    let mut driver = open(DESKTOP, true);
    driver.update(|_, cx| toast::show_in_sidebar(Toast::new("Pinned"), cx));
    settle(&mut driver);
    let sidebar = driver.find(&SIDEBAR).unwrap();
    let footer = driver.find(&SIDEBAR_SETTINGS).unwrap();
    let own = driver.find(&TOAST).unwrap();
    assert_eq!(own.center().x, sidebar.center().x - px(0.5));
    assert!(own.bottom() < footer.top());
    // Another one of the app does not replace it.
    let heard = Rc::new(RefCell::new(vec![]));
    let gone = heard.clone();
    let first = Toast::new("Pinned").when_gone(move |gone_how, _| gone.borrow_mut().push(gone_how));
    driver.update(|_, cx| toast::show_in_sidebar(first, cx));
    show(&mut driver, Toast::new("Other"));
    assert!(heard.borrow().is_empty());
}

#[test]
fn one_of_the_list_goes_with_the_sidebar() {
    let mut driver = open(DESKTOP, false);
    let heard = Rc::new(RefCell::new(vec![]));
    let gone = heard.clone();
    let toast = Toast::new("Pinned").when_gone(move |how, _| gone.borrow_mut().push(how));
    driver.update(|_, cx| toast::show_in_sidebar(toast, cx));
    driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-b",
        Keyboard::Other => "ctrl-b",
    });
    settle(&mut driver);
    assert_eq!(*heard.borrow(), [Gone::Dismissed]);
    assert!(driver.find(&TOAST).is_none());
    // Without the sidebar it is where the others are.
    driver.update(|_, cx| toast::show_in_sidebar(Toast::new("Pinned"), cx));
    settle(&mut driver);
    let own = driver.find(&TOAST).unwrap();
    assert_eq!(own.center().x, DESKTOP.width / 2.);
    assert!(own.top() < px(100.));
}

#[test]
fn the_list_gets_room_for_what_covers_its_end() {
    let mut driver = Driver::open(DESKTOP, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.start(cx);
        let room = toast::room_in_sidebar(cx);
        shell.list_workspaces(room, cx);
        shell
    });
    let height = |driver: &mut Driver| driver.find(&ROOM).map_or(px(0.), |room| room.size.height);
    assert_eq!(height(&mut driver), px(0.));
    let id = driver.update(|_, cx| toast::show_in_sidebar(Toast::new("Pinned"), cx));
    settle(&mut driver);
    let own = driver.find(&TOAST).unwrap();
    assert_eq!(height(&mut driver), own.size.height + px(8.));
    driver.update(|_, cx| toast::dismiss(id, cx));
    settle(&mut driver);
    settle(&mut driver);
    assert_eq!(height(&mut driver), px(0.));
}

#[test]
fn it_can_say_something_else_in_the_rest_of_its_time() {
    let mut driver = open(DESKTOP, false);
    let id = show(&mut driver, Toast::new("Done"));
    driver.wait(millis(2000));
    driver.update(|_, cx| toast::warn_instead(id, "Not all of it", cx));
    driver.wait(millis(190));
    assert_eq!(text(&mut driver).as_deref(), Some("Not all of it"));
    driver.wait(millis(10));
    settle(&mut driver);
    assert_eq!(text(&mut driver), None);
    driver.update(|_, cx| toast::warn_instead(id, "Too late", cx));
    settle(&mut driver);
    assert_eq!(text(&mut driver), None);
}

#[test]
fn something_can_wait_until_nothing_is_shown_in_the_sidebar() {
    let mut driver = open(DESKTOP, false);
    let count = Rc::new(RefCell::new(0));
    let later = |driver: &mut Driver| {
        let count = count.clone();
        let act = move |_: &mut gpui::App| *count.borrow_mut() += 1;
        driver.update(|_, cx| toast::when_sidebar_is_quiet(act, cx));
    };
    later(&mut driver);
    assert_eq!(*count.borrow(), 1, "nothing is shown");
    let id = driver.update(|_, cx| toast::show_in_sidebar(Toast::new("Pinned"), cx));
    later(&mut driver);
    assert_eq!(*count.borrow(), 1);
    driver.update(|_, cx| toast::dismiss(id, cx));
    assert_eq!(*count.borrow(), 2);
}

const BAR: Name = Name::new("bar");
const COUNT: Name = Name::new("count");
const ARCHIVE: Name = Name::new("archive");
const EXIT: Name = Name::new("exit");

#[test]
fn a_bar_stays_below_the_messages_in_the_sidebar() {
    let mut driver = Driver::open(DESKTOP, Preference::Auto, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.start(cx);
        let room = toast::room_in_sidebar(cx);
        shell.list_workspaces(room, cx);
        shell
    });
    let heard = Rc::new(RefCell::new(vec![]));
    let keep = |driver: &mut Driver, state: Option<Use>| {
        let heard = heard.clone();
        let bar = state.map(|state| Bar {
            name: BAR,
            text: (COUNT, "2 selected".into()),
            button: (ARCHIVE, "Archive".into()),
            state,
            close: (EXIT, "Exit".into()),
            hear: Rc::new(move |event, _| heard.borrow_mut().push(event)),
        });
        driver.update(|_, cx| toast::keep_in_sidebar(bar, cx));
        settle(driver);
        settle(driver);
    };
    let room = |driver: &mut Driver| driver.find(&ROOM).unwrap().size.height;
    keep(&mut driver, Some(Use::Ready));
    let bar = driver.find(&BAR).unwrap();
    assert_eq!(room(&mut driver), bar.size.height + px(8.));

    driver.update(|_, cx| toast::show_in_sidebar(Toast::new("Pinned"), cx));
    settle(&mut driver);
    settle(&mut driver);
    let message = driver.find(&TOAST).unwrap();
    assert_eq!(driver.find(&BAR).unwrap(), bar);
    assert_eq!(message.bottom() + px(8.), bar.top());
    assert_eq!(
        room(&mut driver),
        message.size.height + bar.size.height + px(16.)
    );
    driver.wait(millis(2200));
    settle(&mut driver);
    settle(&mut driver);
    assert!(driver.find(&TOAST).is_none());
    assert_eq!(room(&mut driver), bar.size.height + px(8.));

    driver.click(&ARCHIVE);
    driver.click(&EXIT);
    assert_eq!(heard.take(), [BarEvent::Pressed, BarEvent::Closed]);
    keep(&mut driver, Some(Use::Disabled));
    driver.click(&ARCHIVE);
    driver.click(&EXIT);
    assert_eq!(heard.take(), [BarEvent::Closed]);
    keep(&mut driver, Some(Use::Running));
    driver.click(&ARCHIVE);
    driver.click(&EXIT);
    assert!(heard.take().is_empty());

    driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-b",
        Keyboard::Other => "ctrl-b",
    });
    settle(&mut driver);
    assert_eq!(heard.take(), [BarEvent::Hidden]);
    keep(&mut driver, None);
    driver.press(match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-b",
        Keyboard::Other => "ctrl-b",
    });
    settle(&mut driver);
    assert!(driver.find(&BAR).is_none());
    assert_eq!(room(&mut driver), px(0.));
}
