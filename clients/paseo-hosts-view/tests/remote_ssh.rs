//! The form for a daemon that SSH leads to, used without a window. Places are the original's,
//! measured in its web app with what its desktop app adds.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Bounds, ClipboardItem, Entity, Pixels, point, px, size};
use paseo_hosts::{Password, Refusal, Target};
use paseo_hosts_view::{AddRemoteSsh, Back, Connect, Connecting, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

struct Try {
    driver: Driver,
    form: Entity<AddRemoteSsh>,
    asked: Rc<RefCell<Vec<Target>>>,
    went_back: Rc<Cell<bool>>,
}

impl Try {
    fn open() -> Self {
        let mut shell = None;
        let window = size(px(1200.), px(800.));
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let shell = shell.expect("it was made");
        let (asked, went_back) = (Rc::<RefCell<Vec<_>>>::default(), Rc::<Cell<_>>::default());
        let (targets, back) = (asked.clone(), went_back.clone());
        let form = driver.update(|window, cx| {
            let form = cx.new(|cx| AddRemoteSsh::new(window, cx));
            cx.subscribe(&form, move |_, Connect(target), _| {
                targets.borrow_mut().push(target.clone());
            })
            .detach();
            cx.subscribe(&form, move |_, _: &Back, _| back.set(true))
                .detach();
            shell.update(cx, |shell, cx| {
                shell.open_sheet(names::REMOTE_SSH, form.clone(), window, cx);
            });
            form
        });
        let mut form = Self {
            driver,
            form,
            asked,
            went_back,
        };
        form.settle();
        form
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn write(&mut self, field: &Name, text: &str) {
        self.driver.click(&container(field));
        let text = ClipboardItem::new_string(text.to_owned());
        self.driver.update(|_, cx| cx.write_to_clipboard(text));
        self.driver.press(if cfg!(target_os = "macos") {
            "cmd-a cmd-v"
        } else {
            "ctrl-a ctrl-v"
        });
        self.driver.wait(Duration::ZERO);
    }

    fn submit(&mut self) {
        self.driver.click(&names::SSH_SUBMIT);
        self.driver.wait(Duration::ZERO);
    }

    fn update(
        &mut self,
        change: impl FnOnce(&mut AddRemoteSsh, &mut gpui::Window, &mut gpui::Context<AddRemoteSsh>),
    ) {
        let form = self.form.clone();
        self.driver
            .update(|window, cx| form.update(cx, |form, cx| change(form, window, cx)));
        self.settle();
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    #[track_caller]
    fn assert_places(&mut self, places: &[(Name, [f32; 4])]) {
        for (name, [x, y, width, height]) in places {
            let found = self.driver.find(name).expect("an element");
            let place = Bounds::new(point(px(*x), px(*y)), size(px(*width), px(*height)));
            let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(1.);
            let fits = near(found.left(), place.left())
                && near(found.top(), place.top())
                && near(found.size.width, place.size.width)
                && near(found.size.height, place.size.height);
            assert!(fits, "{}: {found:?} instead of {place:?}", name.as_str());
        }
    }
}

fn container(name: &Name) -> Name {
    Name::of(name.as_str(), "container")
}

fn target(machine: &str, password: &str) -> Target {
    Target::Ssh {
        way: machine.parse().expect("an address"),
        password: Password::new(password),
    }
}

#[test]
fn everything_is_where_the_original_has_it() {
    let mut form = Try::open();
    form.assert_places(&[
        (container(&names::SSH_HOST), [365., 379.5, 470., 32.]),
        (container(&names::SSH_PASSWORD), [365., 451.5, 470., 32.]),
        (names::SSH_CANCEL, [365., 507.5, 229., 32.]),
        (names::SSH_SUBMIT, [606., 507.5, 229., 32.]),
    ]);
    form.submit();
    form.settle();
    form.assert_places(&[
        (container(&names::SSH_HOST), [365., 367., 470., 32.]),
        (names::SSH_FAILURE, [365., 407., 470., 17.]),
        (container(&names::SSH_PASSWORD), [365., 464., 470., 32.]),
        (names::SSH_SUBMIT, [606., 520., 229., 32.]),
    ]);
}

#[test]
fn only_an_address_for_ssh_is_tried() {
    let mut form = Try::open();
    form.submit();
    assert!(form.is_there(&names::SSH_FAILURE));
    for wrong in ["   ", "box", "https://box", "ssh://me:secret@box"] {
        form.write(&names::SSH_HOST, wrong);
        form.submit();
        assert!(form.is_there(&names::SSH_FAILURE), "{wrong}");
    }
    assert!(form.asked.borrow().is_empty());
    form.write(&names::SSH_HOST, " ssh://me@box:2222 ");
    form.submit();
    assert!(!form.is_there(&names::SSH_FAILURE));
    assert_eq!(*form.asked.borrow(), [target("ssh://me@box:2222", "")]);
}

#[test]
fn return_connects_from_both_fields_and_leaves_them() {
    let mut form = Try::open();
    form.write(&names::SSH_HOST, "ssh://box");
    form.driver.press("enter");
    assert!(!form.driver.has_focus(&names::SSH_HOST));
    form.update(|form, _, cx| form.fail("no", cx));
    // Spaces belong to a password.
    form.write(&names::SSH_PASSWORD, " secret ");
    form.driver.press("enter");
    let expected = [target("ssh://box", ""), target("ssh://box", " secret ")];
    assert_eq!(*form.asked.borrow(), expected);
}

#[test]
fn nothing_closes_the_form_while_it_tries() {
    let mut form = Try::open();
    form.write(&names::SSH_HOST, "ssh://box");
    form.submit();
    form.submit();
    form.driver.click(&names::SSH_CANCEL);
    form.driver.press("escape");
    form.settle();
    assert!(form.is_there(&names::REMOTE_SSH));
    assert!(!form.went_back.get());
    assert_eq!(form.asked.borrow().len(), 1);
    form.update(|form, _, cx| form.succeed(cx));
    assert!(!form.is_there(&names::REMOTE_SSH));
}

#[test]
fn a_refusal_is_there_until_the_next_try() {
    let mut form = Try::open();
    form.write(&names::SSH_HOST, "ssh://box");
    form.submit();
    let password = ["password".to_owned()];
    let refusal = Refusal::new("password_required", &password, None, "box");
    form.update(|form, window, cx| form.refuse(refusal, window, cx));
    assert!(form.is_there(&names::SSH_REFUSAL));
    assert!(!form.is_there(&names::SSH_FAILURE));
    form.submit();
    assert!(!form.is_there(&names::SSH_REFUSAL));
}

#[test]
fn cancelling_goes_back_to_the_ways() {
    let mut form = Try::open();
    form.driver.click(&names::SSH_CANCEL);
    form.settle();
    assert!(form.went_back.get());
    assert!(!form.is_there(&names::REMOTE_SSH));
}
