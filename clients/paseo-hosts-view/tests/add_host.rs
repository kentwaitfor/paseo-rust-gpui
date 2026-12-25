//! The form for a direct connection, used without a window. Places are the original's, measured in
//! its web app.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Bounds, ClipboardItem, Entity, Pixels, Size, point, px, size};
use paseo_hosts::{Refusal, Target};
use paseo_hosts_view::{AddHost, Connect, Connecting, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, SHEET_CLOSE};
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));

struct Try {
    driver: Driver,
    form: Entity<AddHost>,
    asked: Rc<RefCell<Vec<Target>>>,
}

fn container(name: &Name) -> Name {
    Name::of(name.as_str(), "container")
}

impl Try {
    fn open(window: Size<Pixels>) -> Self {
        let mut shell = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let shell = shell.expect("it was made");
        let asked = Rc::new(RefCell::new(vec![]));
        let heard = asked.clone();
        let form = driver.update(|window, cx| {
            let form = cx.new(|cx| AddHost::new(window, cx));
            cx.subscribe(&form, move |_, Connect(target), _| {
                heard.borrow_mut().push(target.clone());
            })
            .detach();
            shell.update(cx, |shell, cx| {
                shell.open_sheet(names::ADD_HOST, form.clone(), window, cx);
            });
            form
        });
        let mut this = Self {
            driver,
            form,
            asked,
        };
        this.settle();
        this
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn is_open(&mut self) -> bool {
        self.driver.find(&names::ADD_HOST).is_some()
    }

    fn text(&mut self, name: &Name) -> String {
        let heard = self.driver.heard(name).expect("a field");
        heard.value.unwrap_or_default()
    }

    /// Goes to a field and pastes there over everything.
    fn paste(&mut self, name: &Name, text: &str) {
        self.driver.click(&container(name));
        let text = ClipboardItem::new_string(text.to_owned());
        self.driver.update(|_, cx| cx.write_to_clipboard(text));
        let keys = if cfg!(target_os = "macos") {
            "cmd-a cmd-v"
        } else {
            "ctrl-a ctrl-v"
        };
        self.driver.press(keys);
        self.driver.wait(Duration::ZERO);
    }

    /// Goes to a field and types there.
    fn write(&mut self, name: &Name, text: &str) {
        self.driver.click(&container(name));
        self.driver.type_text(text);
    }

    fn failure(&mut self) -> bool {
        self.driver.find(&names::FAILURE).is_some()
    }

    fn update(
        &mut self,
        change: impl FnOnce(&mut AddHost, &mut gpui::Window, &mut gpui::Context<AddHost>),
    ) {
        let form = self.form.clone();
        self.driver
            .update(|window, cx| form.update(cx, |form, cx| change(form, window, cx)));
        self.driver.wait(Duration::ZERO);
    }

    #[track_caller]
    fn assert_places(&mut self, places: &[(Name, [f32; 4])]) {
        for (name, [x, y, width, height]) in places {
            let found = self.driver.find(name).expect("an element");
            let place = Bounds::new(point(px(*x), px(*y)), size(px(*width), px(*height)));
            let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(0.5);
            let fits = near(found.left(), place.left())
                && near(found.top(), place.top())
                && near(found.size.width, place.size.width)
                && near(found.size.height, place.size.height);
            assert!(fits, "{}: {found:?} instead of {place:?}", name.as_str());
        }
    }
}

fn direct(target: &Target) -> (&str, bool, Option<&str>) {
    let Target::Direct {
        uri,
        use_tls,
        password,
        ..
    } = target
    else {
        panic!("a link for pairing");
    };
    let password = password.as_ref().map(paseo_hosts::Password::reveal);
    (uri, *use_tls, password)
}

#[test]
fn everything_is_where_the_original_has_it_in_a_wide_window() {
    let mut form = Try::open(DESKTOP);
    form.assert_places(&[
        (names::MODE, [365., 296.5, 470., 32.]),
        (names::MODE_FORM, [367., 298.5, 232., 28.]),
        (names::MODE_URI, [601., 298.5, 232., 28.]),
        (container(&names::HOST), [365., 369., 346., 32.]),
        (container(&names::PORT), [723., 369., 112., 32.]),
        (names::TLS, [365., 417., 470., 22.]),
        (container(&names::PASSWORD), [365., 479.5, 470., 32.]),
        (names::PASSWORD_EYE, [802., 483.5, 24., 24.]),
        (names::CANCEL, [365., 548.5, 229., 32.]),
        (names::SUBMIT, [606., 548.5, 229., 32.]),
    ]);
}

#[test]
fn everything_is_where_the_original_has_it_on_a_phone() {
    let mut form = Try::open(PHONE);
    form.assert_places(&[
        (names::MODE, [24., 281.8, 342., 44.]),
        (container(&names::HOST), [24., 366.3, 218., 44.]),
        (container(&names::PORT), [254., 366.3, 112., 44.]),
        (names::TLS, [24., 426.3, 342., 22.]),
        (container(&names::PASSWORD), [24., 488.8, 342., 44.]),
        (names::PASSWORD_EYE, [321., 488.8, 44., 44.]),
        (names::CANCEL, [24., 787.5, 165., 44.]),
        (names::SUBMIT, [201., 787.5, 165., 44.]),
    ]);
}

#[test]
fn it_says_what_to_reach() {
    let mut form = Try::open(DESKTOP);
    form.write(&names::HOST, "studio");
    form.driver.click(&names::TLS);
    form.write(&names::PASSWORD, "made up");
    form.driver.click(&names::SUBMIT);
    let asked = form.asked.borrow();
    let [target] = &asked[..] else {
        panic!("it asked {} times", asked.len());
    };
    let expected = ("tcp://studio:6767?ssl=true", true, Some("made up"));
    assert_eq!(direct(target), expected);
}

#[test]
fn it_waits_and_then_goes_away() {
    let mut form = Try::open(DESKTOP);
    form.write(&names::HOST, "studio");
    form.driver.press("tab enter");
    assert_eq!(form.asked.borrow().len(), 1);
    // Nothing works until it is told what came of it.
    form.driver.click(&names::SUBMIT);
    form.driver.click(&names::CANCEL);
    form.driver.click(&names::TLS);
    form.driver.press("escape");
    form.settle();
    assert_eq!(form.asked.borrow().len(), 1);
    assert!(form.is_open());
    assert!(form.driver.find(&names::TLS_CHECKED).is_none());
    form.update(|form, _, cx| form.succeed(cx));
    form.settle();
    assert!(!form.is_open());
}

#[test]
fn a_failure_stays_until_the_next_try_or_the_other_way() {
    let mut form = Try::open(DESKTOP);
    form.driver.click(&names::SUBMIT);
    assert!(form.failure(), "there was no host");
    assert!(form.asked.borrow().is_empty());
    form.write(&names::HOST, "studio");
    assert!(form.failure());
    form.driver.click(&names::SUBMIT);
    assert!(!form.failure());
    form.update(|form, _, cx| form.fail("It did not answer.", cx));
    assert!(form.failure());
    form.driver.click(&names::MODE_URI);
    assert!(!form.failure());
}

#[test]
fn an_address_goes_to_the_fields_when_the_user_leaves_the_host() {
    let mut form = Try::open(DESKTOP);
    form.write(&names::HOST, "https://studio:443");
    assert_eq!(form.text(&names::HOST), "https://studio:443");
    form.driver.click(&container(&names::PORT));
    form.driver.wait(Duration::ZERO);
    assert_eq!(form.text(&names::HOST), "studio");
    assert_eq!(form.text(&names::PORT), "443");
    assert!(form.driver.find(&names::TLS_CHECKED).is_some());
}

#[test]
fn return_leaves_the_host_and_does_not_connect() {
    let mut form = Try::open(DESKTOP);
    form.write(&names::HOST, "https://studio:443");
    form.driver.press("enter");
    form.driver.wait(Duration::ZERO);
    assert!(!form.driver.has_focus(&names::HOST));
    assert_eq!(form.text(&names::HOST), "studio");
    assert_eq!(form.text(&names::PORT), "443");
    assert!(form.asked.borrow().is_empty());
    // The keyboard still reaches the sheet.
    form.driver.press("escape");
    form.settle();
    assert!(!form.is_open());
}

#[test]
fn a_press_on_the_checkbox_turns_what_the_user_saw() {
    let mut form = Try::open(DESKTOP);
    form.write(&names::HOST, "https://studio:443");
    // The address alone would turn it on, and then the press would turn it off.
    form.driver.click(&names::TLS);
    form.driver.wait(Duration::ZERO);
    assert_eq!(form.text(&names::HOST), "studio");
    assert!(form.driver.find(&names::TLS_CHECKED).is_some());
}

#[test]
fn a_pasted_address_goes_to_the_fields_at_once() {
    let mut form = Try::open(DESKTOP);
    form.paste(&names::HOST, "tcp://studio:7000?ssl=true&password=made+up");
    assert_eq!(form.text(&names::HOST), "studio");
    assert_eq!(form.text(&names::PORT), "7000");
    assert!(form.driver.find(&names::TLS_CHECKED).is_some());
    form.driver.click(&names::PASSWORD_EYE);
    assert_eq!(form.text(&names::PASSWORD), "made up");
}

#[test]
fn the_other_way_has_the_same_address_and_height() {
    let mut form = Try::open(DESKTOP);
    form.write(&names::HOST, "studio");
    form.driver.click(&names::MODE_URI);
    form.driver.wait(Duration::ZERO);
    assert_eq!(form.text(&names::URI), "tcp://studio:6767");
    assert!(form.driver.has_focus(&names::URI));
    form.assert_places(&[
        (container(&names::URI), [365., 369., 470., 32.]),
        (names::SUBMIT, [606., 548.5, 229., 32.]),
    ]);
    form.driver.click(&names::MODE_FORM);
    form.driver.wait(Duration::ZERO);
    assert_eq!(form.text(&names::HOST), "studio");
    assert!(form.driver.has_focus(&names::HOST));
}

#[test]
fn a_password_is_asked_for_where_the_uri_has_none() {
    let mut form = Try::open(DESKTOP);
    form.driver.click(&names::MODE_URI);
    form.driver.type_text("tcp://studio:6767");
    form.driver.press("enter");
    let password = ["password".to_owned()];
    let refusal = Refusal::new("password_required", &password, None, "studio:6767");
    form.update(|form, window, cx| form.refuse(refusal, window, cx));
    assert!(form.driver.find(&names::REFUSAL).is_some());
    assert!(form.driver.has_focus(&names::PROMPT));
    form.driver.type_text("made up");
    form.driver.press("enter");
    {
        let asked = form.asked.borrow();
        let expected = ("tcp://studio:6767", false, Some("made up"));
        assert_eq!(direct(&asked[1]), expected);
    }
    form.update(|form, _, cx| form.fail("no", cx));
    // Another daemon doesn't get this password.
    form.write(&names::URI, "9");
    assert!(form.driver.find(&names::PROMPT).is_none());
}

#[test]
fn a_password_shows_only_after_a_press_on_the_eye() {
    const DOTS: &str = "•••••••";
    let mut form = Try::open(DESKTOP);
    form.write(&names::HOST, "studio");
    form.write(&names::PASSWORD, "made up");
    assert_eq!(form.text(&names::PASSWORD), DOTS);
    form.driver.click(&names::PASSWORD_EYE);
    assert_eq!(form.text(&names::PASSWORD), "made up");
    form.driver.click(&names::PASSWORD_EYE);
    assert_eq!(form.text(&names::PASSWORD), DOTS);
    form.driver.click(&names::PASSWORD_EYE);
    form.driver.click(&names::MODE_URI);
    form.driver.click(&names::MODE_FORM);
    form.driver.wait(Duration::ZERO);
    assert_eq!(form.text(&names::PASSWORD), DOTS);
}

#[test]
fn a_link_for_pairing_stays_a_uri() {
    let mut form = Try::open(DESKTOP);
    form.paste(&names::HOST, "https://app.paseo.sh/#offer=made-up");
    form.driver.wait(Duration::ZERO);
    assert_eq!(
        form.text(&names::URI),
        "https://app.paseo.sh/#offer=made-up"
    );
    form.driver.click(&names::MODE_FORM);
    assert!(form.driver.find(&names::URI).is_some());
    let tooltip = Name::of(names::MODE_FORM.as_str(), "tooltip");
    form.driver.hover(&names::MODE_URI);
    form.driver.hover(&names::MODE_FORM);
    form.driver.wait(Duration::from_millis(400));
    assert!(form.driver.find(&tooltip).is_some());
}

#[test]
fn the_keyboard_goes_through_it_as_in_the_original() {
    let mut form = Try::open(DESKTOP);
    let order = [
        SHEET_CLOSE,
        names::MODE_FORM,
        names::MODE_URI,
        names::HOST,
        names::PORT,
        names::TLS,
        names::PASSWORD,
        names::PASSWORD_EYE,
        names::CANCEL,
        names::SUBMIT,
        SHEET_CLOSE,
    ];
    for name in order {
        assert!(form.driver.has_focus(&name), "{}", name.as_str());
        form.driver.press("tab");
    }
    form.driver.click(&container(&names::PORT));
    form.driver.press("tab space");
    assert!(form.driver.find(&names::TLS_CHECKED).is_some());
}

#[test]
fn the_space_bar_turns_the_checkbox() {
    let mut form = Try::open(DESKTOP);
    form.driver.click(&names::TLS);
    form.driver.wait(Duration::ZERO);
    assert!(form.driver.find(&names::TLS_CHECKED).is_some());
    for is_on in [false, true] {
        form.driver.press("space");
        form.driver.wait(Duration::ZERO);
        assert_eq!(form.driver.find(&names::TLS_CHECKED).is_some(), is_on);
    }
}
