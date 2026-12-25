//! The first setup, used without a window. Places are the original's, measured in its web app. The
//! list of steps is shorter here, so those after the first are higher.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Bounds, Entity, EventEmitter, Pixels, SharedString, Size, Window, div, point, px, size,
};
use paseo_settings::{Device, ThemeChoice};
use paseo_settings_view::Choices;
use paseo_setup::{Host, Step};
use paseo_setup_view::{FirstSetup, SetupEvent, names};
use paseo_ui::driver::Driver;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named, SHEET_CLOSE};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::shell::Shell;
use paseo_ui::storage::Memory;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));

const OTHER: Name = Name::new("other");

/// In place of the sheet that adds a project.
struct Other;

impl EventEmitter<Done> for Other {}

impl Filling for Other {
    fn title(&self) -> SharedString {
        "Other".into()
    }

    fn body(&mut self, _: Sizing, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
    }
}

const PROVIDERS: Name = Name::new("providers");

/// In place of the list of providers.
struct Providers;

impl Render for Providers {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div().named(PROVIDERS).h_4()
    }
}

struct Try {
    driver: Driver,
    shell: Entity<Shell>,
    setup: Entity<FirstSetup>,
    choices: Entity<Choices>,
    heard: Rc<RefCell<Vec<SetupEvent>>>,
}

impl Try {
    /// With a daemon that has no projects.
    fn open(window: Size<Pixels>) -> Self {
        let mut made = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            let choices = cx.new(|_| Choices::load(Device::Desk, Rc::new(Memory::default())));
            let list = cx.new(|_| Providers).into();
            let setup = cx.new(|_| FirstSetup::new(false, choices.clone(), list));
            made = Some((cx.entity(), setup, choices));
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let (shell, setup, choices) = made.expect("it was made");
        let heard = Rc::new(RefCell::new(vec![]));
        let (events, own) = (heard.clone(), shell.clone());
        driver.update(|window, cx| {
            window
                .subscribe(&setup, cx, move |setup, event, window, cx| {
                    events.borrow_mut().push(*event);
                    if *event == SetupEvent::Opened {
                        own.update(cx, |shell, cx| {
                            shell.open_sheet(names::SETUP, setup, window, cx);
                        });
                    }
                })
                .detach();
        });
        let mut this = Self {
            driver,
            shell,
            setup,
            choices,
            heard,
        };
        this.update(|setup, cx| {
            let host = Host {
                is_connected: true,
                has_projects: Some(false),
            };
            setup.look_at(host, cx);
        });
        this.settle();
        assert_eq!(this.take_heard(), [SetupEvent::Opened]);
        this
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn update(&mut self, change: impl FnOnce(&mut FirstSetup, &mut gpui::Context<FirstSetup>)) {
        let setup = self.setup.clone();
        self.driver
            .update(|_, cx| setup.update(cx, |setup, cx| change(setup, cx)));
        self.driver.wait(Duration::ZERO);
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::ZERO);
    }

    fn take_heard(&self) -> Vec<SetupEvent> {
        self.heard.take()
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    #[track_caller]
    fn assert_places(&mut self, places: &[(Name, [f32; 4])]) {
        for (name, [x, y, width, height]) in places {
            let found = self.driver.find(name).expect("an element");
            let place = Bounds::new(point(px(*x), px(*y)), size(px(*width), px(*height)));
            let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(0.6);
            let fits = near(found.left(), place.left())
                && near(found.top(), place.top())
                && near(found.size.width, place.size.width)
                && near(found.size.height, place.size.height);
            assert!(fits, "{}: {found:?} instead of {place:?}", name.as_str());
        }
    }

    /// The height of the title depends on the font.
    #[track_caller]
    fn assert_words(&mut self, from: gpui::Point<Pixels>, width: Pixels) {
        let title = self.driver.find(&names::TITLE).unwrap();
        let words = self.driver.find(&names::DESCRIPTION).unwrap();
        assert!((title.top() - from.y).abs() < px(0.6), "{title:?}");
        assert_eq!(words.top() - title.bottom(), px(8.));
        assert_eq!((words.left(), words.size), (from.x, size(width, px(21.))));
    }
}

#[test]
fn everything_is_where_the_original_has_it_in_a_wide_window() {
    let mut setup = Try::open(DESKTOP);
    setup.assert_places(&[
        (
            Name::new("onboarding-modal-card"),
            [160., 80.4, 880., 639.2],
        ),
        (names::step(Step::Appearance), [173., 145.4, 175., 36.]),
        (names::step(Step::Providers), [173., 185.4, 175., 36.]),
        (names::step(Step::Projects), [173., 225.4, 175., 36.]),
        (SHEET_CLOSE, [997., 97.4, 26., 26.]),
    ]);
    setup.assert_words(point(px(385.), px(105.4)), px(630.));
    for name in [names::SKIP, names::CONTINUE] {
        let button = setup.driver.find(&name).unwrap();
        assert_eq!(button.size.height, px(32.));
        assert!((button.top() - px(674.6)).abs() < px(0.6), "{button:?}");
    }
    let go_on = setup.driver.find(&names::CONTINUE).unwrap();
    assert!((go_on.right() - px(1015.)).abs() < px(0.6));
    setup.click(&names::step(Step::Projects));
    let add = setup.driver.find(&names::ADD_PROJECT).unwrap();
    assert_eq!((add.left(), add.size.height), (px(385.), px(32.)));
    let words = setup.driver.find(&names::DESCRIPTION).unwrap();
    assert_eq!(add.top() - words.bottom(), px(24.));
}

#[test]
fn everything_is_where_the_original_has_it_on_a_phone() {
    let mut setup = Try::open(PHONE);
    assert!(!setup.has(&names::step(Step::Appearance)));
    setup.assert_places(&[(SHEET_CLOSE, [334., 102.8, 44., 44.])]);
    setup.assert_words(point(px(24.), px(183.)), px(342.));
    for name in [names::SKIP, names::CONTINUE] {
        let button = setup.driver.find(&name).unwrap();
        assert_eq!(button.size.height, px(44.));
        assert!((button.top() - px(788.)).abs() < px(0.6), "{button:?}");
    }
}

#[test]
fn the_user_goes_through_the_steps_and_back() {
    let mut setup = Try::open(DESKTOP);
    assert!(setup.driver.has_focus(&names::step(Step::Appearance)));
    assert!(!setup.has(&names::BACK));
    setup.click(&names::CONTINUE);
    let words = setup.driver.find(&names::DESCRIPTION).unwrap();
    let list = setup.driver.find(&PROVIDERS).unwrap();
    assert_eq!(list.top() - words.bottom(), px(24.));
    setup.click(&names::CONTINUE);
    setup.click(&names::ADD_PROJECT);
    assert_eq!(setup.take_heard(), [SetupEvent::AddProject]);
    setup.click(&names::BACK);
    assert!(!setup.has(&names::ADD_PROJECT));
    assert!(setup.has(&PROVIDERS));
    setup.click(&names::step(Step::Orchestration));
    assert!(setup.has(&names::TOOLS));
    assert!(!setup.has(&names::SKIP));
    assert!(setup.take_heard().is_empty());
}

#[test]
fn it_waits_behind_the_sheet_that_adds_a_project() {
    for window in [DESKTOP, PHONE] {
        let mut setup = Try::open(window);
        setup.click(&names::CONTINUE);
        setup.click(&names::CONTINUE);
        setup.click(&names::ADD_PROJECT);
        let shell = setup.shell.clone();
        setup.driver.update(|window, cx| {
            let other = cx.new(|_| Other);
            shell.update(cx, |shell, cx| shell.open_sheet(OTHER, other, window, cx));
        });
        setup.settle();
        assert!(setup.has(&OTHER));
        assert!(setup.has(&names::ADD_PROJECT), "it can be seen behind it");
        setup.update(|setup, cx| setup.set_projects(vec!["/work/app".into()], cx));
        setup.driver.press("escape");
        for _ in 0..5 {
            setup.settle();
        }
        assert!(!setup.has(&OTHER));
        // It is on the same step, and can be used again.
        assert_eq!(setup.take_heard(), [SetupEvent::AddProject]);
        setup.click(&names::BACK);
        assert!(!setup.has(&names::ADD_PROJECT));
        setup.driver.press("escape");
        assert_eq!(setup.take_heard(), [SetupEvent::Completed]);
    }
}

#[test]
fn a_theme_is_chosen_at_once() {
    let mut setup = Try::open(DESKTOP);
    setup.click(&paseo_settings_view::names::theme("dark"));
    let choices = setup.choices.clone();
    let theme = setup
        .driver
        .update(|_, cx| choices.read(cx).settings().theme);
    assert_eq!(theme, ThemeChoice::Dark);
}

#[test]
fn the_end_waits_until_the_tools_are_as_the_user_wants() {
    let mut setup = Try::open(DESKTOP);
    setup.click(&names::step(Step::Orchestration));
    setup.click(&names::TOOLS);
    setup.click(&names::CONTINUE);
    let [
        SetupEvent::UseTools {
            is_on: false,
            visit,
        },
    ] = setup.take_heard()[..]
    else {
        panic!("it did not ask for the tools");
    };
    // Nothing can be changed or asked for twice meanwhile.
    setup.click(&names::TOOLS);
    setup.click(&names::CONTINUE);
    assert!(setup.take_heard().is_empty());
    setup.update(|setup, cx| setup.applied(visit, false, cx));
    assert!(setup.has(&names::CONTINUE));
    setup.click(&names::CONTINUE);
    assert_eq!(
        setup.take_heard(),
        [SetupEvent::UseTools {
            is_on: false,
            visit
        }]
    );
    setup.update(|setup, cx| setup.applied(visit, true, cx));
    assert_eq!(setup.take_heard(), [SetupEvent::Completed]);
    setup.settle();
    assert!(!setup.has(&names::SETUP));
}

#[test]
fn skipping_and_closing_complete_it() {
    for name in [names::SKIP, SHEET_CLOSE] {
        let mut setup = Try::open(DESKTOP);
        setup.click(&name);
        setup.settle();
        assert_eq!(setup.take_heard(), [SetupEvent::Completed]);
        assert!(!setup.has(&names::SETUP), "{}", name.as_str());
    }
}

#[test]
fn it_can_be_seen_again_from_its_beginning() {
    let mut setup = Try::open(DESKTOP);
    setup.click(&names::step(Step::Projects));
    setup.click(&names::SKIP);
    setup.settle();
    setup.take_heard();
    setup.update(|setup, cx| setup.reopen(cx));
    setup.settle();
    assert_eq!(setup.take_heard(), [SetupEvent::Opened]);
    assert!(!setup.has(&names::ADD_PROJECT));
    assert!(setup.driver.has_focus(&names::step(Step::Appearance)));
}
