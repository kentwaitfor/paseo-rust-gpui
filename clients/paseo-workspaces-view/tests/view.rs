//! The list, used in the sidebar without a window.

#[allow(dead_code, reason = "the other test uses the rest")]
mod sample;

use std::time::Duration;

use gpui::{Entity, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_workspaces::{Fold, GroupKey, HostId, ProjectKey, State, WorkspaceKey};
use paseo_workspaces_view::{ListEvent, names};
use sample::{App, look, started};

const FRAME: Duration = Duration::from_millis(16);

fn workspace(id: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("srv_parity".into()),
        id: id.into(),
    }
}

fn project(id: &str) -> ProjectKey {
    ProjectKey(format!(r#"["srv_parity","{id}"]"#))
}

fn group(id: &str) -> GroupKey {
    GroupKey::Project(project(id))
}

fn events(driver: &mut Driver, app: &Entity<App>) -> Vec<ListEvent> {
    driver.update(|_, cx| app.update(cx, |app, _| std::mem::take(&mut app.events)))
}

#[test]
fn a_press_says_what_the_user_wants() {
    let (mut driver, app) = started(&look("projects"));
    let new = |project| vec![ListEvent::NewWorkspace(project)];
    let page = "https://github.com/owner/alpha/pull/12";
    for (name, wanted) in [
        (
            names::row(&workspace("w2")),
            vec![ListEvent::Open(workspace("w2"))],
        ),
        (
            names::group_add(&group("alpha")),
            new(Some(project("alpha"))),
        ),
        (names::group_add(&GroupKey::NoProject), new(None)),
        (
            names::first_workspace(&project("empty")),
            new(Some(project("empty"))),
        ),
        (
            names::group_more(&group("beta")),
            vec![ListEvent::ShowWhole(Fold::Group(group("beta")))],
        ),
        (names::PINNED_HEADER, vec![ListEvent::Fold(Fold::Pinned)]),
        (
            shell::SIDEBAR_WORKSPACES,
            vec![ListEvent::Fold(Fold::Workspaces)],
        ),
    ] {
        driver.click(&name);
        assert_eq!(events(&mut driver, &app), wanted, "{name:?}");
    }

    let (mut driver, app) = started(&look("projects"));
    driver.update(|_, cx| app.update(cx, |app, cx| app.keep("w1", cx)));
    driver.click(&names::CHANGE_REQUEST);
    let wanted = [ListEvent::OpenPage(page.into())];
    assert_eq!(
        events(&mut driver, &app),
        wanted,
        "it does not open the row"
    );

    let (mut driver, app) = started(&look("nothing"));
    driver.click(&names::ADD_PROJECT);
    driver.click(&names::IMPORT_SESSION);
    let wanted = [ListEvent::AddProject, ListEvent::ImportSession];
    assert_eq!(events(&mut driver, &app), wanted);
}

#[test]
fn the_keyboard_goes_through_the_list() {
    let (mut driver, app) = started(&look("nothing"));
    let order = [
        shell::MENU_BUTTON,
        shell::SIDEBAR_SEARCH,
        shell::SIDEBAR_NEW_WORKSPACE,
        shell::SIDEBAR_WORKSPACES,
        shell::SIDEBAR_DISPLAY,
        names::ADD_PROJECT,
        names::IMPORT_SESSION,
        shell::SIDEBAR_USAGE,
    ];
    for name in order {
        driver.press("tab");
        assert!(driver.has_focus(&name), "{name:?} has no focus");
    }
    driver.press("shift-tab enter");
    assert_eq!(events(&mut driver, &app), [ListEvent::ImportSession]);
}

#[test]
fn a_tooltip_names_the_display_preferences() {
    let (mut driver, _app) = started(&look("nothing"));
    let button = shell::SIDEBAR_DISPLAY;
    let tooltip = Name::of(button.as_str(), "tooltip");
    driver.hover(&button);
    driver.wait(Duration::from_millis(299));
    assert_eq!(driver.find(&tooltip), None);
    driver.wait(Duration::from_millis(1));
    let place = driver.find(&tooltip).unwrap();
    assert!((place.top() - px(84.)).abs() <= px(0.5), "{place:?}");
    assert_eq!(place.size.height, px(26.5));
}

#[test]
fn a_screen_reader_says_all_that_a_row_shows() {
    let (mut driver, _app) = started(&look("projects"));
    let mut heard = |name: Name| {
        let heard = driver.heard(&name).unwrap();
        (heard.role, heard.label.unwrap_or_default())
    };
    let button = |label: &str| ("Button".to_owned(), label.to_owned());
    assert_eq!(
        heard(names::row(&workspace("w8"))),
        button(&format!(
            "Ready, Pull request #3, {}",
            State::Attention.label()
        ))
    );
    assert_eq!(heard(names::row(&workspace("w10"))), button("Workspace 1"));
    assert_eq!(heard(names::group_header(&group("beta"))), button("beta"));
    assert_eq!(
        heard(names::group_add(&group("beta"))),
        button("Create a new workspace for beta")
    );
}

/// The project at the end of the list has no room for its rows below its header.
#[test]
fn an_opened_group_scrolls_until_its_rows_are_to_see() {
    let (mut driver, _app) = started(&look("projects"));
    driver.click(&names::group_header(&group("alpha")));
    driver.wait(FRAME);
    let header = names::group_header(&group("alpha"));
    let end = driver.find(&header).unwrap().bottom();
    // The footer below the list is as high as it always is.
    let footer = driver.find(&shell::SIDEBAR_FOOTER).unwrap().size.height;
    driver.resize(size(px(1200.), end + footer + px(20.)));
    let before = driver.find(&header).unwrap();
    driver.click(&header);
    driver.wait(FRAME);
    driver.wait(FRAME);
    let (list, after) = (
        driver.find(&names::LIST).unwrap(),
        driver.find(&header).unwrap(),
    );
    assert!(after.top() < before.top(), "{after:?}");
    let last = driver.find(&names::row(&workspace("w9"))).unwrap();
    let shows_all = last.bottom() <= list.bottom();
    assert!(after.top() == list.top() || shows_all, "{after:?} {last:?}");

    // Closing it does not scroll to it.
    driver.click(&header);
    driver.wait(FRAME);
    assert_eq!(driver.find(&names::row(&workspace("w9"))), None);
}

#[test]
fn the_times_go_on_by_themselves() {
    let (mut driver, app) = started(&look("projects"));
    driver.update(|_, cx| app.update(cx, |app, cx| app.keep("w1", cx)));
    let width = |driver: &mut Driver| driver.find(&names::TIMESTAMP).unwrap().size.width;
    let minutes = width(&mut driver);
    // It says 47m, and an hour has one letter less.
    driver.wait(Duration::from_secs(13 * 60 - 1));
    assert_eq!(width(&mut driver), minutes);
    driver.wait(Duration::from_secs(1));
    assert!(width(&mut driver) < minutes);
}

#[test]
fn rows_fade_below_the_top_of_a_wide_sidebar() {
    let (mut wide, _app) = started(&look("projects"));
    let (scrim, list) = (wide.find(&names::TOP_SCRIM), wide.find(&names::LIST));
    let (scrim, list) = (scrim.unwrap(), list.unwrap());
    assert_eq!((scrim.top(), scrim.size.height), (list.top(), px(16.)));
    let (mut phone, _app) = started(&look("nothing-phone"));
    assert_eq!(phone.find(&names::TOP_SCRIM), None);
}
