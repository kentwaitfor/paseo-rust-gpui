//! Uses a tab as a person would, with a stand-in for the program that has the page.

use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;

use async_channel::{Sender, unbounded};
use gpui::prelude::*;
use gpui::{Context, Entity, MouseButton, Pixels, Window, div, point, px, size};
use paseo_browser::{BrowserId, Browsers, Engine, Picture, Pictures, Told, Viewport};
use paseo_browser_link::{Ask, Buffer, Button, PageAsk, PageId, PageTell, PixelArea, Point, Tell};
use paseo_browser_view::{BrowserEvent, BrowserPane, BrowserTabs, Start, names};
use paseo_shortcuts::Platform;
use paseo_ui::driver::Driver;
use paseo_ui::shortcuts;
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;

#[path = "pane/picking.rs"]
mod picking;
#[path = "pane/wishes.rs"]
mod wishes;

/// The program that is not there.
#[derive(Clone, Default)]
struct Program {
    asked: Rc<RefCell<Vec<Ask>>>,
    tells: Rc<RefCell<Option<Sender<Told>>>>,
    starts: Rc<Cell<usize>>,
    is_missing: Rc<Cell<bool>>,
}

impl Engine for Program {
    fn ask(&mut self, ask: &Ask) {
        self.asked.borrow_mut().push(ask.clone());
    }
}

impl Program {
    fn start(&self) -> Start {
        let own = self.clone();
        Box::new(move || {
            own.starts.set(own.starts.get() + 1);
            if own.is_missing.get() {
                return Err(io::ErrorKind::NotFound.into());
            }
            let (sender, told) = unbounded();
            own.tells.replace(Some(sender));
            Ok((Box::new(own.clone()), told))
        })
    }
}

struct Shown {
    pane: Option<Entity<BrowserPane>>,
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().children(self.pane.clone())
    }
}

struct Person {
    driver: Driver,
    program: Program,
    tabs: Entity<BrowserTabs>,
    pane: Entity<BrowserPane>,
    root: Entity<Shown>,
    id: BrowserId,
}

const WIDTH: f32 = 800.;
const HEIGHT: f32 = 600.;
const BAR: f32 = 36.;

impl Person {
    fn at(address: Option<&'static str>) -> Self {
        Self::with(address, Program::default(), true)
    }

    fn with(address: Option<&'static str>, program: Program, is_possible: bool) -> Self {
        let id = BrowserId("tab".into());
        let made = Rc::new(RefCell::new(None));
        let (out, own, start) = (
            made.clone(),
            id.clone(),
            is_possible.then(|| program.start()),
        );
        let driver = Driver::open(
            size(px(WIDTH), px(HEIGHT)),
            Preference::Auto,
            move |window, cx| {
                let tabs = cx.new(|cx| {
                    let mut tabs = BrowserTabs::new(start, cx);
                    tabs.open(own.clone(), address, 5, cx);
                    tabs
                });
                let pane = cx.new(|cx| BrowserPane::new(tabs.clone(), own, window, cx));
                pane.update(cx, |pane, _| pane.set_active(true));
                out.replace(Some((tabs, pane.clone(), cx.entity())));
                Shown { pane: Some(pane) }
            },
        );
        let (tabs, pane, root) = made.take().expect("it was made");
        Self {
            driver,
            program,
            tabs,
            pane,
            root,
            id,
        }
    }

    /// The keys are those of the other systems, wherever the test runs.
    fn has_no_mac(&mut self) {
        let platform = Platform {
            is_mac: false,
            is_desktop: true,
        };
        self.driver.update(|_, cx| shortcuts::pretend(platform, cx));
    }

    /// What was asked since the last time.
    fn asked(&self) -> Vec<Ask> {
        self.program.asked.take()
    }

    fn asked_of_page(&self) -> Vec<PageAsk> {
        let of_page = |ask| match ask {
            Ask::Page { ask, .. } => Some(ask),
            _ => None,
        };
        self.asked().into_iter().filter_map(of_page).collect()
    }

    fn told(&mut self, told: Told) {
        let tells = self.program.tells.borrow().clone().expect("it runs");
        tells.send_blocking(told).expect("somebody hears it");
        self.settle();
    }

    fn settle(&mut self) {
        self.driver.wait(std::time::Duration::from_millis(20));
    }

    fn tells(&mut self, tell: PageTell) {
        self.told(Told::Said(Tell::Page {
            page: PageId(1),
            tell,
        }));
    }

    fn loads(&mut self, loading: bool) {
        self.tells(PageTell::Loading {
            loading,
            back: true,
            forward: false,
        });
    }

    fn address(&mut self) -> String {
        let heard = self.driver.heard(&names::ADDRESS).expect("the field");
        heard.value.unwrap_or_default()
    }
}

fn loaded(address: &str) -> PageAsk {
    PageAsk::Load {
        address: address.into(),
    }
}

fn at(x: f32, y: f32) -> gpui::Point<Pixels> {
    point(px(x), px(y))
}

#[test]
fn a_tab_opens_its_page_in_the_room_below_the_bar() {
    let person = Person::at(Some("localhost:3000"));
    let asked = person.asked();
    let [
        Ask::Open {
            page: PageId(1),
            address,
            view,
        },
        Ask::Page {
            ask: PageAsk::Focus { focused: false },
            ..
        },
        ..,
    ] = &asked[..]
    else {
        panic!("{asked:?}");
    };
    assert_eq!(address, "http://localhost:3000");
    assert_eq!(
        (view.width as f32, view.height as f32),
        (WIDTH, HEIGHT - BAR)
    );
    assert_eq!(person.program.starts.get(), 1);
}

#[test]
fn somebody_types_an_address() {
    let mut person = Person::at(None);
    person.has_no_mac();
    assert_eq!(person.address(), "");
    person.asked();
    person.driver.click(&names::ADDRESS);
    person.driver.type_text("example.com");
    person.driver.press("enter");
    assert_eq!(person.asked_of_page(), [loaded("https://example.com")]);
    assert_eq!(person.address(), "https://example.com");
    assert!(!person.driver.has_focus(&names::ADDRESS));
    // All of it is selected with the next press, so that it is replaced.
    person.driver.press("ctrl-l");
    person.driver.type_text("example.org");
    person.driver.press("enter");
    assert_eq!(person.asked_of_page(), [loaded("https://example.org")]);
}

#[test]
fn the_bar_follows_the_page() {
    let mut person = Person::at(None);
    person.loads(true);
    person.tells(PageTell::Address {
        address: "https://example.com/a".into(),
    });
    assert_eq!(person.address(), "https://example.com/a");
    assert_eq!(
        person
            .driver
            .heard(&names::REFRESH)
            .unwrap()
            .label
            .as_deref(),
        Some("Stop loading")
    );
    person.asked();
    person.driver.click(&names::REFRESH);
    person.driver.click(&names::REFRESH);
    person.driver.click(&names::BACK);
    // There is no way forward.
    person.driver.click(&names::FORWARD);
    assert_eq!(
        person.asked_of_page(),
        [
            PageAsk::Stop,
            PageAsk::Reload { anew: false },
            PageAsk::Back
        ]
    );
}

#[test]
fn a_failure_stands_below_the_bar_until_the_next_load() {
    let mut person = Person::at(None);
    assert!(person.driver.find(&names::ERROR).is_none());
    person.tells(PageTell::LoadFailed {
        address: "http://a/".into(),
        reason: "ERR_FAILED".into(),
    });
    let said = person.driver.heard(&names::ERROR).unwrap().label;
    assert_eq!(said.as_deref(), Some("ERR_FAILED: http://a/"));
    person.loads(true);
    assert!(person.driver.find(&names::ERROR).is_none());
}

#[test]
fn the_pointer_acts_where_it_is_in_the_page() {
    let mut person = Person::at(None);
    person.asked();
    person.driver.click_at(at(100., BAR + 50.));
    let asked = person.asked_of_page();
    let at_page = Point { x: 100., y: 50. };
    let pressed = |ask: &PageAsk, wanted| {
        matches!(ask, PageAsk::Button { at, button: Button::Left, pressed, clicks: 1, .. }
            if *at == at_page && *pressed == wanted)
    };
    assert!(asked.iter().any(|ask| pressed(ask, true)), "{asked:?}");
    assert!(asked.iter().any(|ask| pressed(ask, false)), "{asked:?}");
    assert!(asked.contains(&PageAsk::Focus { focused: true }));
    // A press that began in the page ends there, wherever the pointer is.
    person.driver.carry(at(100., BAR + 50.), at(100., 10.));
    person.driver.let_go(at(100., 10.));
    let asked = person.asked_of_page();
    let above =
        |ask: &PageAsk| matches!(ask, PageAsk::Button { at, pressed: false, .. } if at.y < 0.);
    assert!(asked.iter().any(above), "{asked:?}");
    // One in the bar is not for the page.
    person.driver.click(&names::ADDRESS);
    let of_button = |ask: &PageAsk| matches!(ask, PageAsk::Button { .. });
    assert!(!person.asked_of_page().iter().any(of_button));
    person.driver.move_mouse(at(100., BAR + 50.));
    person.driver.move_mouse(at(100., 10.));
    assert_eq!(person.asked_of_page().last(), Some(&PageAsk::PointerLeft));
}

#[test]
fn the_right_button_and_the_wheel_go_to_the_page() {
    let mut person = Person::at(None);
    let page = names::page(&person.id);
    person.asked();
    person.driver.click_with(MouseButton::Right, &page);
    let right = |ask: &PageAsk| {
        matches!(
            ask,
            PageAsk::Button {
                button: Button::Right,
                ..
            }
        )
    };
    assert_eq!(
        person
            .asked_of_page()
            .iter()
            .filter(|ask| right(ask))
            .count(),
        2
    );
    person.driver.scroll(&page, 40.);
    let asked = person.asked_of_page();
    assert!(
        asked
            .iter()
            .any(|ask| matches!(ask, PageAsk::Wheel { by, .. } if by.y.abs() == 40.)),
        "{asked:?}"
    );
}

#[test]
fn keys_go_to_the_page_except_those_of_the_tab() {
    let mut person = Person::at(None);
    let page = names::page(&person.id);
    person.has_no_mac();
    person.driver.click(&page);
    person.asked();
    person.driver.press("a");
    let asked = person.asked_of_page();
    assert!(
        matches!(&asked[..], [PageAsk::KeyDown { key, .. }, ..] if key.name == "a"),
        "{asked:?}"
    );
    person.driver.press("ctrl-shift-r");
    let asked = person.asked_of_page();
    assert!(asked.contains(&PageAsk::Reload { anew: true }), "{asked:?}");
    assert!(
        !asked
            .iter()
            .any(|ask| matches!(ask, PageAsk::KeyDown { key, .. } if key.name == "r"))
    );
    person.driver.press("ctrl-l");
    assert!(person.driver.has_focus(&names::ADDRESS));
    // In another tab they are not its keys.
    let pane = person.pane.clone();
    person
        .driver
        .update(|_, cx| pane.update(cx, |pane, _| pane.set_active(false)));
    person.asked();
    person.driver.press("ctrl-r");
    assert!(
        !person
            .asked_of_page()
            .contains(&PageAsk::Reload { anew: false })
    );
}

struct Red(u8);

impl Pictures for Red {
    fn pixels(&self) -> (u32, u32) {
        (2, 2)
    }

    fn read(&self, _: Buffer) -> Option<Picture> {
        Some(Picture::Pixels([0, 0, self.0, 255].repeat(4)))
    }
}

#[test]
fn a_picture_is_read_when_it_is_drawn() {
    let mut person = Person::at(None);
    person.asked();
    person.told(Told::Pictures(PageId(1), Box::new(Red(9))));
    let picture = |index| PageTell::Picture {
        buffer: Buffer { set: 0, index },
        changed: PixelArea::default(),
    };
    person.tells(picture(0));
    assert_eq!(
        person.asked_of_page(),
        [PageAsk::PictureRead {
            buffer: Buffer { set: 0, index: 0 }
        }]
    );
    // While the tab is not on the screen, the page goes on and nobody reads its pictures.
    let (root, pane) = (person.root.clone(), person.pane.clone());
    person.driver.update(|_, cx| {
        root.update(cx, |root, cx| {
            root.pane = None;
            cx.notify()
        })
    });
    person.asked();
    person.tells(picture(1));
    assert_eq!(person.asked(), []);
    person.driver.update(|_, cx| {
        root.update(cx, |root, cx| {
            root.pane = Some(pane);
            cx.notify()
        })
    });
    person.settle();
    assert_eq!(
        person.asked_of_page(),
        [PageAsk::PictureRead {
            buffer: Buffer { set: 0, index: 1 }
        }]
    );
}

#[test]
fn a_page_gets_the_size_of_a_device() {
    let mut person = Person::at(None);
    person.asked();
    person.driver.click(&names::DEVICES);
    // The first phone.
    person.driver.click(&names::device(1));
    person.settle();
    let tabs = person.tabs.clone();
    let viewport = person.driver.update(|_, cx| {
        tabs.read(cx)
            .get(&BrowserId("tab".into()))
            .unwrap()
            .viewport
    });
    assert_eq!(
        viewport,
        Viewport::Fixed {
            width: 375,
            height: 667
        }
    );
    let asked = person.asked_of_page();
    let resized = |ask: &PageAsk| matches!(ask, PageAsk::Resize { view } if (view.width, view.height) == (375, 667));
    assert!(asked.iter().any(resized), "{asked:?}");
}

#[test]
fn without_the_program_a_notice_says_so() {
    let program = Program::default();
    program.is_missing.set(true);
    let mut person = Person::with(None, program.clone(), true);
    person.settle();
    assert!(person.driver.find(&names::TROUBLE).is_some());
    assert_eq!(program.starts.get(), 1);
    program.is_missing.set(false);
    person.driver.click(&names::START_AGAIN);
    person.settle();
    assert!(person.driver.find(&names::TROUBLE).is_none());
    assert!(matches!(person.asked()[0], Ask::Open { .. }));
}

#[test]
fn a_program_that_stops_can_be_started_again() {
    let mut person = Person::at(Some("example.com"));
    person.asked();
    person.program.tells.take();
    person.settle();
    assert!(person.driver.find(&names::TROUBLE).is_some());
    person.driver.click(&names::START_AGAIN);
    person.settle();
    let asked = person.asked();
    assert!(
        matches!(&asked[0], Ask::Open { page: PageId(2), address, .. } if address == "https://example.com")
    );
}

#[test]
fn an_app_without_a_browser_says_where_there_is_one() {
    let mut person = Person::with(None, Program::default(), false);
    assert!(person.driver.find(&names::TROUBLE).is_some());
    assert!(person.driver.find(&names::ADDRESS).is_none());
    assert!(person.driver.find(&names::START_AGAIN).is_none());
}

#[test]
fn tabs_are_kept_and_closed_ones_are_not() {
    let mut person = Person::at(Some("example.com"));
    let kept = |person: &mut Person| {
        let text = person
            .driver
            .update(|_, cx| storage(cx).read(Browsers::NAME));
        Browsers::read(text.as_deref())
            .all()
            .map(|browser| browser.address.as_str().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(&mut person), ["https://example.com"]);
    person.asked();
    let (tabs, id) = (person.tabs.clone(), person.id.clone());
    person
        .driver
        .update(|_, cx| tabs.update(cx, |tabs, cx| tabs.close(&id, cx)));
    assert_eq!(kept(&mut person), [""; 0]);
    assert_eq!(person.asked_of_page(), [PageAsk::Close]);
}

#[test]
fn a_page_asks_for_a_tab_beside_it() {
    let mut person = Person::at(None);
    let wanted = Rc::new(RefCell::new(vec![]));
    let (tabs, heard) = (person.tabs.clone(), wanted.clone());
    person.driver.update(|_, cx| {
        let hear = move |_, event: &BrowserEvent, _: &mut gpui::App| {
            if let BrowserEvent::WantsTab { from, address } = event {
                heard
                    .borrow_mut()
                    .push((from.clone(), address.as_str().to_owned()));
            }
        };
        cx.subscribe(&tabs, hear).detach();
    });
    person.tells(PageTell::WantsPage {
        address: "https://example.com/new".into(),
    });
    assert_eq!(
        wanted.take(),
        [(person.id.clone(), "https://example.com/new".to_owned())]
    );
}
