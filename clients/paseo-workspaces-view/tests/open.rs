//! What stands above the chat of an open workspace. The places are those that Paseo's own interface
//! test has on its screens with an answer of an agent.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, Pixels, Size, Window, div, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_client::chat::Time;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::shell::{Screen, Shell};
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{Closing, Heading, Launch, State, Subject, Tab};
use paseo_workspaces_view::{
    HeaderOffers, HeaderView, NewTab, SwitcherView, TabsEvent, TabsView, names,
};

const WIDE: Size<Pixels> = size(px(1440.), px(900.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
const MINUTE: i64 = 60_000;

#[derive(Default)]
struct Views {
    header: Option<Entity<HeaderView>>,
    tabs: Option<Entity<TabsView>>,
    events: Vec<TabsEvent>,
}

type Handle = Rc<RefCell<Views>>;

struct Body(Entity<TabsView>);

impl Render for Body {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

fn opened(size: Size<Pixels>, heading: Option<Heading>, tabs: Vec<Tab>) -> (Driver, Handle) {
    let handle = Handle::default();
    let views = handle.clone();
    let driver = Driver::open(size, Preference::Auto, move |window, cx| {
        let switcher = cx.new(|cx| {
            let mut switcher = SwitcherView::new(cx);
            switcher.show(&tabs, cx);
            switcher
        });
        let heard = views.clone();
        cx.subscribe(&switcher, move |_, _, event: &TabsEvent, _| {
            heard.borrow_mut().events.push(event.clone());
        })
        .detach();
        let header = cx.new(|cx| {
            let mut header = HeaderView::new(switcher, cx);
            header.show(heading, HeaderOffers::default(), cx);
            header
        });
        let row = cx.new(|cx| {
            let clock = |_: &gpui::App| {
                let now = Timestamp::from_millisecond(10 * MINUTE).expect("a time");
                now.to_zoned(TimeZone::UTC)
            };
            let mut row = TabsView::new(clock, cx);
            row.show(tabs, cx);
            row
        });
        let heard = views.clone();
        cx.subscribe(&row, move |_, _, event: &TabsEvent, _| {
            heard.borrow_mut().events.push(event.clone());
        })
        .detach();
        let body = cx.new(|_| Body(row.clone()));
        let mut shell = Shell::new(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        let screen = Screen {
            header: Some(header.clone().into()),
            actions: None,
            body: body.into(),
        };
        shell.show(screen, cx);
        shell.start(cx);
        let mut views = views.borrow_mut();
        views.header = Some(header);
        views.tabs = Some(row);
        shell
    });
    (driver, handle)
}

fn heading(title: &str, project: Option<&str>) -> Option<Heading> {
    Some(Heading {
        title: title.into(),
        project: project.map(Into::into),
        folder: Some("/repo".into()),
        branch: None,
    })
}

fn agent(id: &str) -> Subject {
    Subject::Agent(id.into())
}

fn tab(id: &str, title: Option<&str>, state: State) -> Tab {
    Tab {
        subject: agent(id),
        title: title.map(Into::into),
        state: Some(state),
        is_selected: false,
        is_unsaved: false,
        setup: None,
        provider: None,
        last_activity: Some(Time(5 * MINUTE)),
        address: None,
    }
}

fn tabs(count: usize, selected: usize) -> Vec<Tab> {
    let tab = |at: usize| Tab {
        is_selected: at == selected,
        ..tab(
            &format!("agent-{at}"),
            Some("A title of some length"),
            State::Done,
        )
    };
    (0..count).map(tab).collect()
}

fn place(driver: &mut Driver, name: &Name) -> Bounds<Pixels> {
    driver.find(name).unwrap_or_else(|| panic!("no {name:?}"))
}

#[test]
fn the_title_stands_beside_its_project_in_a_wide_window() {
    let (mut driver, _) = opened(WIDE, heading("main", Some("repo")), vec![]);
    let title = place(&mut driver, &names::HEADER_TITLE);
    let project = place(&mut driver, &names::HEADER_PROJECT);
    assert_eq!(title.left(), px(332.));
    assert_eq!(project.left() - title.right(), px(8.));
    // Fonts differ in how high they are, but not in where their middle is.
    assert!((title.center().y - px(17.5)).abs() <= px(0.5), "{title:?}");
    assert_eq!(title.center().y, project.center().y);

    let (mut driver, _) = opened(WIDE, heading("Repo", Some("repo")), vec![]);
    assert!(driver.find(&names::HEADER_PROJECT).is_none());
}

#[test]
fn the_title_stands_above_its_project_on_a_phone() {
    let (mut driver, _) = opened(PHONE, heading("Repo", Some("repo")), tabs(2, 0));
    let title = place(&mut driver, &names::HEADER_TITLE);
    let project = place(&mut driver, &names::HEADER_PROJECT);
    assert_eq!((title.left(), project.left()), (px(64.), px(64.)));
    assert_eq!(title.bottom(), project.top());
    let middle = (title.top() + project.bottom()) / 2.;
    assert!((middle - px(35.5)).abs() <= px(1.), "{title:?} {project:?}");
    assert!(driver.find(&names::TABS).is_none());
}

#[test]
fn a_place_is_kept_for_the_title_until_it_is_known() {
    for (window, width) in [(WIDE, 220.), (PHONE, 140.)] {
        let (mut driver, _) = opened(window, None, vec![]);
        let missing = place(&mut driver, &names::HEADER_LOADING);
        assert_eq!(missing.size, size(px(width), px(22.)));
    }
}

#[test]
fn tabs_are_where_they_are_in_the_original() {
    let (mut driver, _) = opened(WIDE, None, tabs(3, 0));
    let row = place(&mut driver, &names::TABS);
    assert_eq!(
        row,
        Bounds::new(point(px(320.), px(36.)), size(px(1120.), px(36.)))
    );
    let first = place(&mut driver, &names::tab(&agent("agent-0")));
    let second = place(&mut driver, &names::tab(&agent("agent-1")));
    assert_eq!(first.origin, point(px(326.), px(39.5)));
    assert_eq!(first.size.height, px(28.));
    assert_eq!(second.left() - first.right(), px(4.));
}

#[test]
fn a_press_on_a_tab_selects_it() {
    let (mut driver, views) = opened(WIDE, None, tabs(3, 0));
    driver.click(&names::tab(&agent("agent-2")));
    let wanted = [TabsEvent::Select(agent("agent-2"))];
    assert_eq!(views.borrow().events, wanted);
}

#[test]
fn the_row_scrolls_to_the_selected_tab() {
    let (mut driver, views) = opened(WIDE, None, tabs(30, 0));
    let last = names::tab(&agent("agent-29"));
    let row = place(&mut driver, &names::TABS);
    assert!(place(&mut driver, &last).left() > row.right());
    let view = views.borrow().tabs.clone().expect("the tabs");
    driver.update(|_, cx| view.update(cx, |view, cx| view.show(tabs(30, 29), cx)));
    let last = place(&mut driver, &last);
    assert!(last.right() <= row.right(), "{last:?}");
}

/// A mouse has no wheel for sideways.
#[test]
fn the_wheel_moves_a_full_row_of_tabs() {
    let (mut driver, _) = opened(WIDE, None, tabs(30, 0));
    let (first, last) = (
        names::tab(&agent("agent-0")),
        names::tab(&agent("agent-29")),
    );
    let start = place(&mut driver, &first);
    let row = place(&mut driver, &names::TABS);
    driver.scroll(&names::TABS, 200.);
    assert_eq!(place(&mut driver, &first).left(), start.left() - px(200.));
    driver.scroll(&names::TABS, 99_999.);
    assert!(place(&mut driver, &last).right() <= row.right());
    driver.scroll(&names::TABS, -99_999.);
    assert_eq!(place(&mut driver, &first), start);
}

#[test]
fn a_tab_tells_more_after_the_mouse_rested_on_it() {
    let mut all = tabs(1, 0);
    all[0].subject = agent("0123456789");
    let (mut driver, _) = opened(WIDE, None, all);
    let tab = names::tab(&agent("0123456789"));
    let tooltip = Name::of(tab.as_str(), "tooltip");
    driver.hover(&tab);
    driver.wait(Duration::from_millis(350));
    assert!(driver.find(&tooltip).is_none());
    driver.wait(Duration::from_millis(100));
    let (tab, tooltip) = (place(&mut driver, &tab), place(&mut driver, &tooltip));
    assert_eq!(tooltip.top() - tab.bottom(), px(8.));
}

#[test]
fn a_terminal_has_a_tab_as_an_agent_does() {
    let subject = Subject::Terminal("0123456789".into());
    let terminal = Tab {
        subject: subject.clone(),
        last_activity: None,
        address: None,
        ..tab("", Some("zsh"), State::Running)
    };
    let (mut driver, views) = opened(WIDE, None, vec![terminal]);
    let name = names::tab(&subject);
    assert!(driver.find(&names::TAB_BADGE).is_some());
    driver.hover(&name);
    driver.wait(Duration::from_millis(450));
    // Only its title: one line with the space around it.
    let tooltip = place(&mut driver, &Name::of(name.as_str(), "tooltip"));
    assert!(tooltip.size.height < px(40.), "{tooltip:?}");
    driver.click(&name);
    assert_eq!(views.borrow().events, [TabsEvent::Select(subject)]);
}

#[test]
fn a_mark_tells_how_the_agent_is() {
    // How far from the right and the bottom of the tab's icon, and how large.
    for (state, beyond, width) in [
        (State::Running, 5., 14.),
        (State::Waiting, 5., 14.),
        (State::NeedsInput, 3., 12.),
        (State::Failed, 2., 8.),
        (State::Attention, 2., 8.),
    ] {
        let (mut driver, _) = opened(WIDE, None, vec![tab("a", Some("Title"), state)]);
        let own = place(&mut driver, &names::tab(&agent("a")));
        let badge = place(&mut driver, &names::TAB_BADGE);
        let icon = own.origin + point(px(8. + 14.), px(7. + 14.));
        assert_eq!(badge.bottom_right() - icon, point(px(beyond), px(beyond)));
        assert_eq!(badge.size, size(px(width), px(width)), "{state:?}");
    }
    let (mut driver, _) = opened(WIDE, None, vec![tab("a", None, State::Done)]);
    assert!(driver.find(&names::TAB_BADGE).is_none());
}

#[test]
fn on_a_phone_the_header_opens_a_list_of_the_tabs() {
    let (mut driver, handle) = opened(PHONE, heading("main", Some("repo")), tabs(3, 1));
    let button = place(&mut driver, &names::SWITCHER_BUTTON);
    // The buttons for the menu and, where there is one, for the side panel follow without a gap.
    let menu = place(&mut driver, &names::HEADER_MENU_BUTTON);
    assert_eq!((button.right(), menu.right()), (menu.left(), px(378.)));
    assert_eq!(button.top(), px(14.));
    assert_eq!(button.size, size(px(44.), px(44.)));

    let option = |at: usize| Name::of("workspace-tab-switcher", format!("option-{at}"));
    assert!(driver.find(&option(0)).is_none());
    driver.click(&names::SWITCHER_BUTTON);
    driver.wait(Duration::from_secs(1));
    let first = place(&mut driver, &option(0));
    let second = place(&mut driver, &option(1));
    assert_eq!(first.size.width, px(390.));
    assert_eq!(second.top(), first.bottom());

    driver.click(&option(2));
    let chosen = [TabsEvent::Select(agent("agent-2"))];
    assert_eq!(handle.borrow().events, chosen);
    driver.wait(Duration::from_secs(1));
    assert!(driver.find(&option(0)).is_none());
}

/// A phone with the list of three tabs open.
fn listed() -> (Driver, Handle) {
    let (mut driver, handle) = opened(PHONE, heading("main", None), tabs(3, 1));
    driver.click(&names::SWITCHER_BUTTON);
    driver.wait(Duration::from_secs(1));
    (driver, handle)
}

#[test]
fn a_tab_in_the_list_has_a_menu() {
    let (mut driver, handle) = listed();
    let item = |at: usize, name: &str| {
        let menu = names::listed_tab_menu(&agent(&format!("agent-{at}")));
        Name::of(menu.as_str(), name)
    };
    let button = |at: usize| names::listed_tab_menu_button(&agent(&format!("agent-{at}")));
    assert_eq!(place(&mut driver, &button(0)).size, size(px(28.), px(28.)));
    let said = driver.heard(&button(0)).and_then(|heard| heard.label);
    assert_eq!(
        said.as_deref(),
        Some("Open menu for A title of some length")
    );

    for (name, closing) in [
        ("close-above", Closing::Left),
        ("close-below", Closing::Right),
    ] {
        driver.click(&button(1));
        driver.wait(Duration::from_secs(1));
        driver.click(&item(1, name));
        driver.wait(Duration::from_secs(1));
        let events = std::mem::take(&mut handle.borrow_mut().events);
        assert_eq!(events, [TabsEvent::Close(closing, agent("agent-1"))]);
        // The list is still there.
        assert!(driver.find(&item(1, name)).is_none());
        assert!(driver.find(&button(1)).is_some());
    }

    // There is none above the first.
    driver.click(&button(0));
    driver.wait(Duration::from_secs(1));
    driver.click(&item(0, "close-above"));
    assert!(handle.borrow().events.is_empty());
}

#[test]
fn the_list_of_the_tabs_ends_with_buttons_for_new_ones() {
    for (button, launch) in [
        (names::SWITCHER_NEW_AGENT, Launch::Agent),
        (names::SWITCHER_NEW_TERMINAL, Launch::Terminal),
    ] {
        let (mut driver, handle) = listed();
        driver.click(&button);
        driver.wait(Duration::from_secs(1));
        assert_eq!(
            handle.borrow().events,
            [TabsEvent::New(NewTab::Launch(launch))]
        );
        assert!(driver.find(&button).is_none());
    }
}

#[test]
fn a_wide_window_has_no_list_of_the_tabs() {
    let (mut driver, _) = opened(WIDE, heading("main", None), tabs(3, 1));
    assert!(driver.find(&names::SWITCHER_BUTTON).is_none());
}

#[test]
fn a_tab_looks_hovered_while_its_menu_is_open() {
    let subject = Subject::Terminal("t".into());
    let own = Tab {
        subject: subject.clone(),
        ..tab("", Some("zsh"), State::Done)
    };
    let (mut driver, _) = opened(WIDE, None, vec![own, tab("a", Some("Title"), State::Done)]);
    let (chip, cross) = (names::tab(&subject), names::close_tab(&subject));
    assert!(driver.find(&cross).is_none());
    driver.right_click(&chip);
    driver.wait(Duration::ZERO);
    assert!(driver.find(&cross).is_some());
    // As in the original, it stays so until the mouse moves elsewhere.
    driver.press("escape");
    assert!(driver.find(&cross).is_some());
    driver.hover(&names::tab(&agent("a")));
    assert!(driver.find(&cross).is_none());
}

#[test]
fn a_phone_has_the_menu_at_the_edge_and_not_beside_the_title() {
    let (mut driver, _) = opened(WIDE, heading("Repo", Some("repo")), vec![]);
    let title = place(&mut driver, &names::HEADER_TITLE);
    let button = place(&mut driver, &names::HEADER_MENU_BUTTON);
    assert_eq!(button.left() - title.right(), px(8.));
    assert_eq!(button.size, size(px(26.), px(26.)));
    driver.click(&names::HEADER_MENU_BUTTON);
    assert!(driver.find(&names::COPY_FOLDER).is_some());
    // It is in none.
    assert!(driver.find(&names::COPY_BRANCH).is_none());

    let (mut driver, _) = opened(PHONE, heading("Repo", Some("repo")), vec![]);
    let button = place(&mut driver, &names::HEADER_MENU_BUTTON);
    assert_eq!((button.top(), button.right()), (px(14.), px(378.)));
    assert_eq!(button.size, size(px(44.), px(44.)));
    driver.click(&names::HEADER_MENU_BUTTON);
    driver.wait(Duration::from_secs(1));
    let item = place(&mut driver, &names::COPY_FOLDER);
    assert_eq!(item.size.width, px(390. - 2. * 4.), "it is a sheet");
}
