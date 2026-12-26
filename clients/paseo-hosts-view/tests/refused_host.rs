//! The sheet about a host whose daemon refuses the app, used without a window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, px, size};
use paseo_hosts::{Password, Refusal};
use paseo_hosts_view::{RefusedHost, Reply, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));

struct Try {
    driver: Driver,
    sheet: Entity<RefusedHost>,
    replies: Rc<RefCell<Vec<Reply>>>,
}

fn refusal(reason: &str) -> Refusal {
    Refusal::new(reason, &[], Some("Not today"), "Desk")
}

impl Try {
    fn open(reason: &str) -> Self {
        let mut shell = None;
        let mut driver = Driver::open(DESKTOP, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let shell = shell.expect("it was made");
        let replies = Rc::new(RefCell::new(vec![]));
        let heard = replies.clone();
        let sheet = driver.update(|window, cx| {
            let sheet = cx.new(|cx| RefusedHost::new("Desk", refusal(reason), window, cx));
            cx.subscribe(&sheet, move |_, reply: &Reply, _| {
                heard.borrow_mut().push(reply.clone());
            })
            .detach();
            shell.update(cx, |shell, cx| {
                shell.open_sheet_over(names::REFUSED, sheet.clone(), window, cx);
            });
            sheet
        });
        let mut this = Self {
            driver,
            sheet,
            replies,
        };
        this.settle();
        this
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn text(&mut self) -> String {
        let heard = self.driver.heard(&names::HOST_PASSWORD).expect("a field");
        heard.value.unwrap_or_default()
    }

    fn update(
        &mut self,
        change: impl FnOnce(&mut RefusedHost, &mut Window, &mut Context<RefusedHost>),
    ) {
        let sheet = self.sheet.clone();
        self.driver
            .update(|window, cx| sheet.update(cx, |sheet, cx| change(sheet, window, cx)));
        self.driver.wait(Duration::ZERO);
    }
}

fn password(text: &str) -> Reply {
    Reply::Password(Password::new(text.to_owned()).expect("a password"))
}

#[test]
fn it_takes_another_password() {
    let mut app = Try::open("incorrect_password");
    assert!(!app.is_there(&names::REFUSED_RETRY));
    app.driver.click(&names::REFUSED_SUBMIT);
    assert!(app.is_there(&names::HOST_PASSWORD_ERROR));
    assert_eq!(app.replies.take(), []);

    app.driver
        .click(&Name::of(names::HOST_PASSWORD.as_str(), "container"));
    app.driver.type_text("made up");
    assert!(!app.is_there(&names::HOST_PASSWORD_ERROR));
    app.driver.press("enter");
    assert_eq!(app.replies.take(), [password("made up")]);

    // Nothing works until it is told what came of it.
    app.driver.click(&names::REFUSED_SUBMIT);
    app.driver.click(&names::REFUSED_DISMISS);
    app.driver.press("escape");
    app.settle();
    assert_eq!(app.replies.take(), []);
    assert!(app.is_there(&names::REFUSED));

    app.update(|sheet, window, cx| sheet.refuse(true, window, cx));
    assert!(app.is_there(&names::HOST_PASSWORD_ERROR));
    assert_eq!(app.text(), "");

    app.driver
        .click(&Name::of(names::HOST_PASSWORD.as_str(), "container"));
    app.driver.type_text("another");
    app.driver.click(&names::REFUSED_SUBMIT);
    assert_eq!(app.replies.take(), [password("another")]);
    app.update(|sheet, _, cx| sheet.finish(cx));
    app.settle();
    assert!(!app.is_there(&names::REFUSED));
}

#[test]
fn the_password_stays_when_nobody_answers() {
    let mut app = Try::open("password_required");
    app.driver.type_text("made up");
    app.driver.press("enter");
    assert_eq!(
        app.replies.take(),
        [password("made up")],
        "it has the keyboard"
    );
    app.update(|sheet, _, cx| sheet.fail("Nobody is there", cx));
    assert!(app.is_there(&names::HOST_PASSWORD_ERROR));
    assert_eq!(app.text().chars().count(), "made up".len());
}

#[test]
fn it_tries_again_after_another_refusal() {
    let mut app = Try::open("closed");
    assert!(app.is_there(&names::REFUSED_FROM_HOST));
    assert!(!app.is_there(&names::HOST_PASSWORD));
    app.driver.click(&names::REFUSED_RETRY);
    assert_eq!(app.replies.take(), [Reply::Retry]);
    app.update(|sheet, _, cx| sheet.fail("Nobody is there", cx));
    assert!(app.is_there(&names::REFUSED_ERROR));
    app.driver.press("escape");
    app.settle();
    assert_eq!(app.replies.take(), [Reply::Dismiss]);
    assert!(!app.is_there(&names::REFUSED));
}

#[test]
fn the_keyboard_is_at_the_first_button_after_a_wrong_password() {
    let mut app = Try::open("incorrect_password");
    app.driver.type_text("made up");
    app.driver.press("enter");
    app.replies.take();
    app.update(|sheet, window, cx| sheet.refuse(true, window, cx));
    app.settle();
    app.driver.press("enter");
    app.settle();
    assert_eq!(app.replies.take(), [Reply::Dismiss]);
}
