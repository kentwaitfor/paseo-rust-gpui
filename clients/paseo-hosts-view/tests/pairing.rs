//! The ways to add a daemon and the form for a pairing link, used without a window. Places are the
//! original's, measured in its web app.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Bounds, ClipboardItem, Entity, Pixels, Size, point, px, size};
use paseo_hosts::{About, Endpoint, Password, Question, Refusal, ServerId, Target};
use paseo_hosts_view::{
    AddHost, Back, Connect, Connecting, PairLink, Trust, Trusted, Way, Ways, names,
};
use paseo_ui::card::text_name;
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, SHEET_CLOSE};
use paseo_ui::sheet::Filling;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));

const FIRST: &str = "relay://relay.example:443/srv_a?key=AAAA&ssl=true";
const SECOND: &str = "relay://relay.example:443/srv_b?key=BBBB&ssl=true";

fn container(name: &Name) -> Name {
    Name::of(name.as_str(), "container")
}

fn open<F: Filling>(
    window: Size<Pixels>,
    name: Name,
    make: impl FnOnce(&mut gpui::Window, &mut gpui::Context<F>) -> F,
) -> (Driver, Entity<F>) {
    let mut shell = None;
    let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
        shell = Some(cx.entity());
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell.start(cx);
        shell
    });
    let shell = shell.expect("it was made");
    let filling = driver.update(|window, cx| {
        let filling = cx.new(|cx| make(window, cx));
        shell.update(cx, |shell, cx| {
            shell.open_sheet(name, filling.clone(), window, cx);
        });
        filling
    });
    settle(&mut driver);
    (driver, filling)
}

fn settle(driver: &mut Driver) {
    for _ in 0..60 {
        driver.wait(Duration::from_millis(16));
    }
}

#[track_caller]
fn assert_places(driver: &mut Driver, places: &[(Name, [f32; 4])]) {
    for (name, [x, y, width, height]) in places {
        let found = driver.find(name).expect("an element");
        let place = Bounds::new(point(px(*x), px(*y)), size(px(*width), px(*height)));
        let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(0.5);
        let fits = near(found.left(), place.left())
            && near(found.top(), place.top())
            && near(found.size.width, place.size.width)
            && near(found.size.height, place.size.height);
        assert!(fits, "{}: {found:?} instead of {place:?}", name.as_str());
    }
}

struct Try {
    driver: Driver,
    form: Entity<PairLink>,
    asked: Rc<RefCell<Vec<Target>>>,
    went_back: Rc<RefCell<bool>>,
}

impl Try {
    fn open(window: Size<Pixels>) -> Self {
        let (mut driver, form) = open(window, names::PAIR, PairLink::new);
        let asked = Rc::new(RefCell::new(vec![]));
        let went_back = Rc::new(RefCell::new(false));
        let (targets, back) = (asked.clone(), went_back.clone());
        driver.update(|_, cx| {
            cx.subscribe(&form, move |_, Connect(target), _| {
                targets.borrow_mut().push(target.clone());
            })
            .detach();
            cx.subscribe(&form, move |_, _: &Back, _| *back.borrow_mut() = true)
                .detach();
        });
        Self {
            driver,
            form,
            asked,
            went_back,
        }
    }

    fn paste(&mut self, link: &str) {
        self.driver.click(&container(&names::LINK));
        let text = ClipboardItem::new_string(link.to_owned());
        self.driver.update(|_, cx| cx.write_to_clipboard(text));
        let keys = if cfg!(target_os = "macos") {
            "cmd-a cmd-v"
        } else {
            "ctrl-a ctrl-v"
        };
        self.driver.press(keys);
        self.driver.wait(Duration::ZERO);
    }

    fn pair(&mut self) {
        self.driver.click(&names::LINK_SUBMIT);
        self.driver.wait(Duration::ZERO);
    }

    fn update(
        &mut self,
        change: impl FnOnce(&mut PairLink, &mut gpui::Window, &mut gpui::Context<PairLink>),
    ) {
        let form = self.form.clone();
        self.driver
            .update(|window, cx| form.update(cx, |form, cx| change(form, window, cx)));
        self.driver.wait(Duration::ZERO);
    }

    fn refuse(&mut self) {
        let password = ["password".to_owned()];
        let refusal = Refusal::new("password_required", &password, None, "srv_a");
        self.update(|form, window, cx| form.refuse(refusal, window, cx));
    }

    fn is_open(&mut self) -> bool {
        self.driver.find(&names::PAIR).is_some()
    }

    fn password(&self) -> Option<String> {
        let asked = self.asked.borrow();
        let Some(Target::Relay { password, .. }) = asked.last() else {
            panic!("not a link for pairing");
        };
        password.as_ref().map(Password::reveal).map(str::to_owned)
    }
}

#[test]
fn everything_is_where_the_original_has_it_in_a_wide_window() {
    let mut form = Try::open(DESKTOP);
    assert_places(
        &mut form.driver,
        &[
            (container(&names::LINK), [365., 417., 470., 32.]),
            (names::LINK_CANCEL, [365., 473., 229., 32.]),
            (names::LINK_SUBMIT, [606., 473., 229., 32.]),
        ],
    );
    form.pair();
    assert_places(
        &mut form.driver,
        &[
            (container(&names::LINK), [365., 404.5, 470., 32.]),
            (names::LINK_CANCEL, [365., 485.5, 229., 32.]),
            (names::LINK_SUBMIT, [606., 485.5, 229., 32.]),
        ],
    );
    let (mut ways, _) = open(DESKTOP, names::WAYS, |_, _| Ways);
    assert_places(
        &mut ways,
        &[
            (names::WAY_DIRECT, [365., 310., 470., 71.]),
            (names::WAY_SSH, [365., 397., 470., 71.]),
            (names::WAY_LINK, [365., 484., 470., 71.]),
        ],
    );
}

#[test]
fn everything_is_where_the_original_has_it_on_a_phone() {
    let (mut ways, _) = open(PHONE, names::WAYS, |_, _| Ways);
    // What SSH does takes one or two lines, which depends on the font.
    let ssh = ways.find(&names::WAY_SSH).unwrap();
    let below = f32::from(ssh.bottom()) + 16.;
    assert_places(
        &mut ways,
        &[
            (names::WAY_DIRECT, [24., 408.4, 342., 71.]),
            (
                names::WAY_SSH,
                [24., 495.4, 342., f32::from(ssh.size.height)],
            ),
            (names::WAY_LINK, [24., below, 342., 71.]),
        ],
    );
    // A browser scrolls the original's sheet up to the field, so only the distances are the same.
    let mut form = Try::open(PHONE);
    let link = form.driver.find(&container(&names::LINK)).unwrap();
    let submit = form.driver.find(&names::LINK_SUBMIT).unwrap();
    assert_eq!(link.size, size(px(342.), px(44.)));
    assert_eq!(submit.size.height, px(44.));
    assert_eq!(submit.top() - link.top(), px(68.));
}

#[test]
fn a_way_closes_the_list_and_says_which_one_it_is() {
    for (name, expected) in [
        (names::WAY_DIRECT, Way::Direct),
        (names::WAY_SSH, Way::RemoteSsh),
        (names::WAY_LINK, Way::PairingLink),
    ] {
        let (mut driver, ways) = open(DESKTOP, names::WAYS, |_, _| Ways);
        let chosen = Rc::new(RefCell::new(None));
        let heard = chosen.clone();
        driver.update(|_, cx| {
            cx.subscribe(&ways, move |_, way: &Way, _| {
                *heard.borrow_mut() = Some(*way);
            })
            .detach();
        });
        driver.click(&name);
        settle(&mut driver);
        assert_eq!(*chosen.borrow(), Some(expected));
        assert!(driver.find(&names::WAYS).is_none());
    }
}

#[test]
fn a_link_pairs_and_the_form_waits_for_how_that_went() {
    let mut form = Try::open(DESKTOP);
    assert!(form.driver.has_focus(&names::LINK));
    form.paste(FIRST);
    // The key does nothing in the original.
    form.driver.press("enter");
    assert!(form.asked.borrow().is_empty());
    form.pair();
    assert_eq!(form.password(), None);
    // While it tries, nothing closes it and nothing asks again.
    form.pair();
    form.driver.click(&names::LINK_CANCEL);
    form.driver.press("escape");
    settle(&mut form.driver);
    assert!(form.is_open());
    assert_eq!(form.asked.borrow().len(), 1);
    assert!(!*form.went_back.borrow());
    form.update(|form, _, cx| form.fail("no", cx));
    assert!(form.driver.find(&names::LINK_FAILURE).is_some());
    form.pair();
    assert_eq!(form.asked.borrow().len(), 2);
    form.update(|form, _, cx| form.succeed(cx));
    settle(&mut form.driver);
    assert!(!form.is_open());
}

#[test]
fn text_that_is_no_link_is_wrong_until_there_is_one() {
    let mut form = Try::open(DESKTOP);
    form.paste("https://app.paseo.sh");
    form.pair();
    assert!(form.driver.find(&names::LINK_FAILURE).is_some());
    assert!(form.asked.borrow().is_empty());
    form.paste(FIRST);
    form.pair();
    assert!(form.driver.find(&names::LINK_FAILURE).is_none());
    assert_eq!(form.asked.borrow().len(), 1);
}

#[test]
fn a_daemon_gets_the_password_that_the_user_typed_for_it() {
    let mut form = Try::open(DESKTOP);
    form.paste(FIRST);
    form.pair();
    form.refuse();
    assert!(form.driver.find(&names::LINK_REFUSAL).is_some());
    assert!(form.driver.has_focus(&names::LINK_PASSWORD));
    form.driver.type_text("made up");
    form.pair();
    assert_eq!(form.password().as_deref(), Some("made up"));
    form.refuse();
    form.paste(SECOND);
    assert!(form.driver.find(&names::LINK_PASSWORD).is_none());
    assert!(form.driver.find(&names::LINK_REFUSAL).is_none());
    form.pair();
    assert_eq!(form.password(), None);
}

#[test]
fn cancel_goes_back_to_the_ways_and_closing_does_not() {
    let mut form = Try::open(DESKTOP);
    form.driver.click(&names::LINK_CANCEL);
    settle(&mut form.driver);
    assert!(!form.is_open());
    assert!(*form.went_back.borrow());
    let mut form = Try::open(DESKTOP);
    form.driver.click(&SHEET_CLOSE);
    settle(&mut form.driver);
    assert!(!form.is_open());
    assert!(!*form.went_back.borrow());
}

#[test]
fn cancel_goes_back_from_a_direct_connection_too() {
    let (mut driver, form) = open(DESKTOP, names::ADD_HOST, AddHost::new);
    let went_back = Rc::new(RefCell::new(false));
    let back = went_back.clone();
    driver.update(|_, cx| {
        cx.subscribe(&form, move |_, _: &Back, _| *back.borrow_mut() = true)
            .detach();
    });
    driver.click(&names::CANCEL);
    settle(&mut driver);
    assert!(driver.find(&names::ADD_HOST).is_none());
    assert!(*went_back.borrow());
}

fn asks(about: About) -> (Driver, Rc<RefCell<bool>>) {
    let question = Question {
        server_id: ServerId::new("srv_a").unwrap(),
        fingerprint: "AAAA BBBB".into(),
        relay: Endpoint::read("relay.example:443").unwrap(),
        about,
    };
    let (mut driver, trust) = open(DESKTOP, names::TRUST, |_, _| Trust(question));
    let agreed = Rc::new(RefCell::new(false));
    let heard = agreed.clone();
    driver.update(|_, cx| {
        cx.subscribe(&trust, move |_, _: &Trusted, _| *heard.borrow_mut() = true)
            .detach();
    });
    (driver, agreed)
}

#[test]
fn a_new_daemon_is_trusted_with_the_button_or_not_at_all() {
    for (name, expected) in [
        (names::TRUST_CONNECT, true),
        (names::TRUST_CANCEL, false),
        (SHEET_CLOSE, false),
    ] {
        let (mut driver, agreed) = asks(About::NewHost);
        for text in ["Host", "srv_a", "Key fingerprint", "AAAA BBBB", "Relay"] {
            assert!(driver.find(&text_name(text)).is_some(), "{text}");
        }
        driver.click(&name);
        settle(&mut driver);
        assert!(driver.find(&names::TRUST).is_none());
        assert_eq!(*agreed.borrow(), expected);
    }
}

#[test]
fn another_key_is_shown_beside_the_known_one_and_cancel_comes_last() {
    let left = |driver: &mut Driver, name| driver.find(&name).unwrap().left();
    let (mut driver, _) = asks(About::KeyChanged {
        label: "Box".into(),
        fingerprint: "CCCC".into(),
    });
    for text in ["Box (srv_a)", "Saved key", "CCCC", "New key", "AAAA BBBB"] {
        assert!(driver.find(&text_name(text)).is_some(), "{text}");
    }
    let cancel = left(&mut driver, names::TRUST_CANCEL);
    assert!(left(&mut driver, names::TRUST_CONNECT) < cancel);

    let (mut driver, _) = asks(About::ChangedConnection {
        label: "srv_a".into(),
    });
    assert!(driver.find(&text_name("Saved host")).is_some());
    assert!(driver.find(&text_name("srv_a")).is_some());
    let cancel = left(&mut driver, names::TRUST_CANCEL);
    assert!(cancel < left(&mut driver, names::TRUST_CONNECT));
}
