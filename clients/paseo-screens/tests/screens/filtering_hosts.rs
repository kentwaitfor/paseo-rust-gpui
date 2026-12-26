//! The list of workspaces with only some of the hosts, and the badges that tell where each one is.

use paseo_screens::{Machine, Reach};
use paseo_ui::host_badge::HostBadge;
use paseo_ui::icon::Icon;
use paseo_ui::names as shell;
use paseo_workspaces_view::names as list;

use super::hosts::SECOND;
use super::*;

const FIRST: &str = "host";

fn id(host: &str) -> HostId {
    HostId(host.into())
}

fn of(host: &str) -> Name {
    list::row(&WorkspaceKey {
        host: id(host),
        id: "one".into(),
    })
}

/// A host elsewhere, which has a badge.
fn told_by(name: &'static str) -> Told {
    Told {
        machine: Machine {
            label: name.into(),
            badge: Some(HostBadge {
                machine: Icon::Laptop,
                ink: None,
                name: Some(name.into()),
            }),
            ..Machine::default()
        },
        ..App::told(agents(), true)
    }
}

/// Two hosts with the same workspaces.
fn open_two(size: Size<Pixels>, kept: &Rc<Memory>) -> App {
    let mut app = App::open_again(size, kept);
    app.add_second();
    app.tell_as(FIRST, told_by("Desk"));
    app.tell_as(SECOND, told_by("Attic"));
    app
}

impl App {
    fn filter_by_host(&mut self, choices: &[Name]) {
        self.driver.click(&shell::SIDEBAR_DISPLAY);
        self.settle();
        self.driver.click(&list::DISPLAY_HOSTS);
        self.settle();
        for choice in choices {
            self.driver.click(choice);
            self.settle();
        }
        self.driver.press("escape");
        self.settle();
        self.driver.press("escape");
        self.settle();
    }

    fn listed(&mut self) -> [bool; 2] {
        [FIRST, SECOND].map(|host| self.is_there(&of(host)))
    }

    fn badges(&mut self) -> [bool; 2] {
        [FIRST, SECOND].map(|host| self.is_there(&list::host_badge(&id(host))))
    }
}

#[test]
fn the_list_has_only_the_chosen_hosts() {
    let kept = Rc::new(Memory::default());
    let mut app = open_two(WIDE, &kept);
    assert_eq!(app.listed(), [true, true]);
    let [first, second] = [FIRST, SECOND].map(|host| list::host_choice(&id(host)));
    app.filter_by_host(std::slice::from_ref(&second));
    assert_eq!(app.listed(), [false, true]);
    // The menu stays open for more than one.
    app.filter_by_host(&[first, second]);
    assert_eq!(app.listed(), [true, false]);

    let mut app = open_two(WIDE, &kept);
    assert_eq!(app.listed(), [true, false], "it is kept");
    app.filter_by_host(&[list::ALL_HOSTS]);
    assert_eq!(app.listed(), [true, true]);
}

#[test]
fn one_host_is_nothing_to_choose_from() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&shell::SIDEBAR_DISPLAY);
    app.settle();
    assert!(app.is_there(&list::DISPLAY_SHOW));
    assert!(!app.is_there(&list::DISPLAY_HOSTS));
}

#[test]
fn a_removed_host_leaves_the_filter() {
    let kept = Rc::new(Memory::default());
    let mut app = open_two(WIDE, &kept);
    app.filter_by_host(&[list::host_choice(&id(SECOND))]);
    let screens = app.screens.clone();
    app.driver.update(|window, cx| {
        screens.update(cx, |screens, cx| {
            screens.remove_host(&id(SECOND), window, cx);
        });
    });
    app.settle();
    assert_eq!(app.listed(), [true, false]);
    // It does not hide the others when it comes back.
    let mut app = open_two(WIDE, &kept);
    assert_eq!(app.listed(), [true, true]);
}

#[test]
fn a_row_tells_its_host_while_there_are_several() {
    let mut app = open_two(WIDE, &Rc::default());
    assert_eq!(app.badges(), [true, true]);
    app.filter_by_host(&[list::host_choice(&id(SECOND))]);
    assert_eq!(app.badges(), [false, false]);
}

#[test]
fn a_phone_tells_the_host_below_the_title() {
    let mut app = open_two(PHONE, &Rc::default());
    app.driver.click(&shell::MENU_BUTTON);
    app.settle();
    app.driver.click(&of(SECOND));
    app.settle();
    assert_eq!(app.badges(), [false, true]);
}

#[test]
fn nothing_is_above_the_list_before_it_is_there() {
    let kept = Rc::new(Memory::default());
    let away = || Told {
        host: None,
        is_connected: false,
        reach: Reach::Connecting,
        ..Told::default()
    };
    let has_header = |kept: &Rc<Memory>| {
        let mut app = App::open_again(WIDE, kept);
        app.add_second();
        app.tell_as(FIRST, away());
        app.tell_as(SECOND, away());
        assert!(app.is_there(&list::LOADING));
        app.is_there(&shell::SIDEBAR_DISPLAY)
    };
    assert!(!has_header(&kept));
    let mut app = open_two(WIDE, &kept);
    app.filter_by_host(&[list::host_choice(&id(SECOND))]);
    drop(app);
    // As in Paseo, a filter for hosts can be taken away already.
    assert!(has_header(&kept));
}
