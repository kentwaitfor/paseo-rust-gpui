//! Uses the page of a new tab as a person would. The places are those of Paseo's web app: see
//! `new-tab-pictures.ts`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, point, px, size};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use paseo_new_tab_view::names::{self, archived_agent, launch, profile};
use paseo_new_tab_view::{Chosen, NewTabView, Offer, Profile};
use paseo_shortcuts::Action;
use paseo_ui::driver::Driver;
use paseo_ui::icon::Icon;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use paseo_workspaces::{Dock, Launch, Surroundings};
use paseo_workspaces_view::ArchivedAgent;

/// Of the page itself, in a window of 1200 by 800.
const WIDE: Size<Pixels> = size(px(880.), px(728.));
const REPOSITORY: Surroundings = Surroundings {
    is_repository: true,
    has_pull_request: false,
    has_browser: false,
    is_compact: false,
};

struct Page(Entity<NewTabView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

struct Person {
    driver: Driver,
    view: Entity<NewTabView>,
    heard: Rc<RefCell<Vec<Chosen>>>,
}

fn now() -> Zoned {
    let now: Timestamp = "2026-06-15T12:00:00Z".parse().unwrap();
    now.to_zoned(TimeZone::UTC)
}

/// In a repository, with so many archived agents.
fn offer(profiles: &[&str], archived: usize) -> Offer {
    let profile = |name: &&str| Profile {
        id: (*name).into(),
        name: (*name).into(),
        icon: None,
    };
    let agent = |number: usize| ArchivedAgent {
        id: number.to_string(),
        title: Some(format!("Agent {number}").into()),
        icon: Icon::Bot,
        archived_at: now().timestamp() - Duration::from_secs(60 * number as u64),
    };
    Offer {
        around: REPOSITORY,
        profiles: profiles.iter().map(profile).collect(),
        archived: (1..=archived).map(agent).collect(),
        ..Offer::default()
    }
}

impl Person {
    fn new(size: Size<Pixels>, offer: Offer) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let (out, events) = (made.clone(), Rc::clone(&heard));
        let mut driver = Driver::open(size, Preference::Auto, move |_, cx| {
            let view = cx.new(|cx| NewTabView::new(|_| now(), cx));
            view.update(cx, |view, cx| view.offer(offer, cx));
            cx.subscribe(&view, move |_: &mut Page, _, event: &Chosen, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(view.clone()));
            Page(view)
        });
        let view: Entity<NewTabView> = made.take().expect("it was made");
        driver.update(|window, cx| view.update(cx, |view, cx| view.focus(window, cx)));
        Self {
            driver,
            view,
            heard,
        }
    }

    fn offer(&mut self, offer: Offer) {
        let view = self.view.clone();
        self.driver
            .update(|_, cx| view.update(cx, |view, cx| view.offer(offer, cx)));
    }

    fn answer(&mut self, action: Action) -> bool {
        let view = self.view.clone();
        self.driver
            .update(|_, cx| view.update(cx, |view, cx| view.answer(action, cx)))
    }

    /// The left and the top side, the width and the height.
    fn place(&mut self, name: &Name) -> [f32; 4] {
        let place = self.driver.find(name).expect("it is drawn");
        [
            place.left(),
            place.top(),
            place.size.width,
            place.size.height,
        ]
        .map(f32::from)
    }

    fn heard(&self) -> Vec<Chosen> {
        self.heard.take()
    }
}

#[test]
fn everything_is_where_the_original_has_it() {
    let mut own = Person::new(WIDE, offer(&["htop", "claude"], 4));
    for (name, place) in [
        (names::LIST, [250., 88., 380., 288.]),
        (launch(Launch::Agent), [250., 88., 380., 44.]),
        (launch(Launch::Terminal), [250., 136., 380., 44.]),
        (launch(Launch::Diff), [250., 184., 380., 44.]),
        (names::EDIT_PROFILES, [612., 260., 20., 20.]),
        (profile("htop"), [250., 284., 380., 44.]),
        (profile("claude"), [250., 332., 380., 44.]),
        (names::ARCHIVED, [250., 376., 380., 196.]),
        (archived_agent("1"), [250., 432., 380., 44.]),
        (archived_agent("3"), [250., 528., 380., 44.]),
    ] {
        assert_eq!(own.place(&name), place, "{name:?}");
    }
    assert_eq!(own.driver.find(&archived_agent("4")), None);
    // How wide it is depends on the font.
    let [left, top, width, height] = own.place(&names::SHOW_ALL_ARCHIVED);
    assert_eq!((left + width, top, height), (634., 406., 24.));
}

#[test]
fn a_low_page_scrolls_and_has_less_space_above() {
    let mut own = Person::new(size(px(580.), px(348.)), offer(&["htop", "claude"], 4));
    assert_eq!(own.place(&names::LIST), [100., 30., 380., 288.]);
    assert_eq!(own.place(&archived_agent("3")), [100., 470., 380., 44.]);
    let mut narrow = Person::new(size(px(300.), px(200.)), offer(&["htop"], 0));
    let [left, top, width, _] = narrow.place(&names::LIST);
    assert_eq!([left, top, width], [24., 24., 252.]);
}

#[test]
fn archived_agents_do_not_move_the_list() {
    let mut own = Person::new(WIDE, offer(&["htop"], 0));
    let list = own.place(&names::LIST);
    assert_eq!(own.driver.find(&names::ARCHIVED), None);
    own.offer(offer(&["htop"], 3));
    assert_eq!(own.place(&names::LIST), list);
    assert_eq!(own.driver.find(&names::SHOW_ALL_ARCHIVED), None);
    own.offer(offer(&["htop"], 5));
    assert_eq!(own.place(&names::LIST), list);
    assert!(own.driver.find(&names::SHOW_ALL_ARCHIVED).is_some());
}

#[test]
fn arrows_go_around_the_rows() {
    let mut own = Person::new(WIDE, offer(&["htop"], 1));
    assert!(own.driver.has_focus(&launch(Launch::Agent)));
    for (key, row) in [
        ("down", launch(Launch::Terminal)),
        ("down", launch(Launch::Diff)),
        ("down", profile("htop")),
        ("down", archived_agent("1")),
        ("down", launch(Launch::Agent)),
        ("up", archived_agent("1")),
        ("up", profile("htop")),
    ] {
        own.driver.press(key);
        assert!(own.driver.has_focus(&row), "{key} to {row:?}");
    }
    own.driver.press("enter");
    assert_eq!(own.heard(), [Chosen::Profile("htop".into())]);
    // A press beside the rows goes back to the first one.
    own.driver.click_at(point(px(5.), px(5.)));
    assert!(own.driver.has_focus(&launch(Launch::Agent)));
    // More to choose from leaves the keyboard where it is.
    own.driver.press("down");
    own.offer(offer(&["htop", "claude"], 4));
    assert!(own.driver.has_focus(&launch(Launch::Terminal)));
}

#[test]
fn a_press_says_what_is_wanted() {
    let mut own = Person::new(WIDE, offer(&["htop"], 4));
    for (name, wanted) in [
        (launch(Launch::Agent), Chosen::Launch(Launch::Agent)),
        (launch(Launch::Diff), Chosen::Launch(Launch::Diff)),
        (profile("htop"), Chosen::Profile("htop".into())),
        (names::EDIT_PROFILES, Chosen::ProfileSettings),
        (archived_agent("2"), Chosen::Archived("2".into())),
        (names::SHOW_ALL_ARCHIVED, Chosen::AllArchived),
    ] {
        own.driver.click(&name);
        assert_eq!(own.heard(), [wanted]);
    }
}

#[test]
fn no_terminal_starts_while_another_one_does() {
    let busy = Offer {
        is_making_terminal: true,
        ..offer(&["htop"], 0)
    };
    let mut own = Person::new(WIDE, busy);
    own.driver.click(&launch(Launch::Terminal));
    own.driver.click(&profile("htop"));
    own.driver.press("enter");
    assert!(!own.answer(Action::NewTerminal));
    assert_eq!(own.heard(), []);
    own.driver.click(&launch(Launch::Agent));
    assert_eq!(own.heard(), [Chosen::Launch(Launch::Agent)]);
}

#[test]
fn keys_choose_here_before_they_mean_the_workspace() {
    let mut own = Person::new(WIDE, offer(&[], 0));
    for (action, wanted) in [
        (Action::NewAgent, Some(Launch::Agent)),
        (Action::NewTerminal, Some(Launch::Terminal)),
        (Action::ShowChanges, Some(Launch::Diff)),
        (Action::ShowFiles, None),
        (Action::NewBrowser, None),
        (Action::NewTab, None),
    ] {
        assert_eq!(own.answer(action), wanted.is_some(), "{action:?}");
        let wanted: Vec<_> = wanted.map(Chosen::Launch).into_iter().collect();
        assert_eq!(own.heard(), wanted);
    }
}

#[test]
fn the_explorer_starts_with_the_changes_and_leaves_the_keys_alone() {
    let explorer = Offer {
        dock: Dock::Explorer,
        ..offer(&[], 4)
    };
    let mut own = Person::new(size(px(400.), px(700.)), explorer);
    let rows = [
        Launch::Changes,
        Launch::Terminal,
        Launch::Diff,
        Launch::Files,
        Launch::Agent,
    ];
    let tops = rows.map(|row| own.place(&launch(row))[1]);
    assert!(tops.is_sorted(), "{tops:?}");
    assert_eq!(own.driver.find(&names::ARCHIVED), None);
    assert!(!own.answer(Action::ShowFiles));
    assert_eq!(own.heard(), []);
}
