//! The list, used in the sidebar without a window.

#[allow(dead_code, reason = "the other test uses the rest")]
mod sample;

use std::time::Duration;

use gpui::{Entity, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::{self as shell, Name};
use paseo_workspaces::{Action, Body, Fold, GroupKey, HostId, ProjectKey, State, WorkspaceKey};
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

/// Moves the mouse over a row, and lets the list draw what it shows then.
fn point_at(driver: &mut Driver, row: &str) {
    driver.hover(&names::row(&workspace(row)));
    driver.wait(FRAME);
}

#[test]
fn a_row_under_the_mouse_has_a_menu() {
    let (mut driver, app) = started(&look("projects"));
    let (own, other) = (workspace("w3"), workspace("w4"));
    assert_eq!(driver.find(&names::kebab(&own)), None);
    point_at(&mut driver, "w3");
    let kebab = driver.find(&names::kebab(&own)).unwrap();
    let row = driver.find(&names::row(&own)).unwrap();
    assert_eq!(kebab.size, size(px(18.), px(18.)));
    // The end of a row has 12 points, and the button goes 7 into them.
    assert_eq!(kebab.right(), row.right() - px(5.));
    assert!(driver.find(&names::SCRIM).is_some());
    assert_eq!(driver.find(&names::kebab(&other)), None);
    assert_eq!(
        driver.heard(&names::kebab(&own)).unwrap().label.as_deref(),
        Some("Workspace actions")
    );

    // It stays while its menu is open, wherever the mouse is.
    driver.click(&names::kebab(&own));
    driver.wait(Duration::from_secs(1));
    let item = names::menu_item("copy-path", &own);
    assert!(driver.find(&item).is_some());
    driver.hover(&item);
    driver.wait(FRAME);
    assert!(driver.find(&names::kebab(&own)).is_some());
    assert!(driver.find(&names::SCRIM).is_some());
    driver.click(&item);
    let wanted = [ListEvent::Act(own.clone(), Action::CopyPath)];
    assert_eq!(
        events(&mut driver, &app),
        wanted,
        "it does not open the row"
    );

    point_at(&mut driver, "w4");
    assert_eq!(driver.find(&names::kebab(&own)), None);
    assert!(driver.find(&names::kebab(&other)).is_some());
}

#[test]
fn the_menu_offers_what_fits_the_workspace() {
    let (mut driver, _app) = started(&look("projects"));
    let mut offers = |id: &str| {
        let key = workspace(id);
        driver.right_click(&names::row(&key));
        driver.wait(Duration::from_secs(1));
        let row = driver.find(&names::row(&key)).unwrap();
        let menu = driver.find(&names::context_menu(&key)).expect(id);
        // In whole points, as a browser tells it.
        assert_eq!(
            menu.left(),
            row.center().x.floor(),
            "{id}: where the mouse is"
        );
        let all = ["mark-as-read", "mark-as-unread", "pin"];
        let there = all.map(|what| driver.find(&names::menu_item(what, &key)).is_some());
        let pin = driver.heard(&names::menu_item("pin", &key)).unwrap();
        driver.press("escape");
        driver.wait(Duration::from_secs(1));
        (there, pin.label.unwrap_or_default())
    };
    assert_eq!(offers("w8"), ([true, false, true], "Pin to top".into()));
    assert_eq!(offers("w10"), ([false, true, true], "Pin to top".into()));
    assert_eq!(offers("w3"), ([false, false, true], "Pin to top".into()));
    assert_eq!(offers("w1").1, "Unpin");
}

#[test]
fn a_workspace_is_archived_with_one_press() {
    let (mut driver, app) = started(&look("projects"));
    let own = workspace("w3");
    let button = names::archive_button(&own);
    point_at(&mut driver, "w3");
    let place = driver.find(&button).unwrap();
    let kebab = driver.find(&names::kebab(&own)).unwrap();
    assert_eq!(place.size, size(px(18.), px(18.)));
    assert_eq!(
        (place.right(), place.top()),
        (kebab.left() - px(8.), kebab.top())
    );
    driver.click(&button);
    let wanted = [ListEvent::Act(own.clone(), Action::Archive)];
    assert_eq!(
        events(&mut driver, &app),
        wanted,
        "it does not open the row"
    );

    // The menu has it too.
    driver.click(&names::kebab(&own));
    driver.wait(Duration::from_secs(1));
    driver.click(&names::menu_item("archive", &own));
    assert_eq!(events(&mut driver, &app), wanted);
}

#[test]
fn a_project_has_a_menu_at_the_mouse() {
    let (mut driver, app) = started(&look("projects"));
    let (key, title) = driver.update(|_, cx| {
        let list = app.update(cx, |app, _| app.list());
        let Body::Groups(groups) = list.workspaces.body else {
            panic!("no groups");
        };
        let mut projects = groups.into_iter().filter_map(|own| match own.key {
            GroupKey::Project(key) => Some((key, own.title.unwrap(), own.homes)),
            _ => None,
        });
        let (key, title, homes) = projects.next().unwrap();
        assert_eq!(homes.len(), 1);
        ((key, homes), title)
    });
    let (key, homes) = key;
    let header = names::group_header(&GroupKey::Project(key.clone()));
    let item = names::remove_project(&key);
    driver.right_click(&header);
    driver.wait(Duration::from_secs(1));
    let menu = driver.find(&names::project_menu(&key)).unwrap();
    assert_eq!(menu.size.width, px(220.));
    assert_eq!(
        menu.left(),
        driver.find(&header).unwrap().center().x.floor()
    );
    driver.click(&item);
    driver.wait(Duration::from_secs(1));
    let wanted = [ListEvent::RemoveProject(homes[0].clone(), title)];
    assert_eq!(events(&mut driver, &app), wanted, "it does not fold");

    // While that goes on, it says so and can't be chosen again.
    driver.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.removing.insert(homes[0].id.clone());
            app.show(cx);
        });
    });
    driver.wait(FRAME);
    assert!(driver.find(&names::REMOVING).is_some());
    driver.right_click(&header);
    driver.wait(Duration::from_secs(1));
    let heard = driver.heard(&item).unwrap();
    assert_eq!(heard.label.as_deref(), Some("Removing..."));
    driver.click(&item);
    assert_eq!(events(&mut driver, &app), []);
}

#[test]
fn folders_open_only_from_a_daemon_on_this_machine() {
    let (mut driver, app) = started(&look("projects"));
    let project = driver.update(|_, cx| {
        let Body::Groups(groups) = app.update(cx, |app, _| app.list()).workspaces.body else {
            panic!("no groups");
        };
        let mut keys = groups.into_iter().filter_map(|own| match own.key {
            GroupKey::Project(key) => Some(key),
            _ => None,
        });
        keys.next().unwrap()
    });
    let (key, header) = (
        workspace("w1"),
        names::group_header(&GroupKey::Project(project.clone())),
    );
    let of_workspace = names::menu_item("open-folder", &key);
    let of_project = names::open_project_folder(&project);
    for is_near in [false, true] {
        driver.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.is_near = is_near;
                app.show(cx);
            });
        });
        driver.right_click(&header);
        driver.wait(Duration::from_secs(1));
        assert_eq!(driver.find(&of_project).is_some(), is_near);
        driver.press("escape");
        driver.wait(Duration::from_secs(1));
        driver.right_click(&names::row(&key));
        driver.wait(Duration::from_secs(1));
        assert_eq!(driver.find(&of_workspace).is_some(), is_near);
        if !is_near {
            driver.press("escape");
            driver.wait(Duration::from_secs(1));
        }
    }
    // Below the labels.
    let top = |driver: &mut Driver, what| driver.find(&names::menu_item(what, &key)).unwrap().top();
    let tops = ["labels", "open-folder", "select"].map(|what| top(&mut driver, what));
    assert!(tops.is_sorted(), "{tops:?}");
    driver.click(&of_workspace);
    driver.wait(Duration::from_secs(1));
    assert_eq!(
        events(&mut driver, &app),
        [ListEvent::Act(key, Action::OpenFolder)]
    );
    driver.right_click(&header);
    driver.wait(Duration::from_secs(1));
    driver.click(&of_project);
    let events = events(&mut driver, &app);
    let [ListEvent::OpenFolder(folder)] = &events[..] else {
        panic!("{events:?}");
    };
    assert!(folder.starts_with('/'), "{folder}");
}

#[test]
fn a_project_leads_to_its_settings_and_opens_in_a_window_if_the_app_has_several() {
    let (mut driver, app) = started(&look("projects"));
    let (key, home) = driver.update(|_, cx| {
        let Body::Groups(groups) = app.update(cx, |app, _| app.list()).workspaces.body else {
            panic!("no groups");
        };
        let mut projects = groups.into_iter().filter_map(|own| match own.key {
            GroupKey::Project(key) => Some((key, own.homes[0].clone())),
            _ => None,
        });
        projects.next().unwrap()
    });
    let header = names::group_header(&GroupKey::Project(key.clone()));
    let (settings, window) = (
        names::open_project_settings(&key),
        names::open_project_window(&key),
    );
    for (is_near, has_windows) in [(false, true), (true, false), (true, true)] {
        driver.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.is_near = is_near;
                app.show(cx);
                let view = app.view.clone();
                view.update(cx, |view, cx| view.offer_windows(has_windows, cx));
            });
        });
        driver.right_click(&header);
        driver.wait(Duration::from_secs(1));
        assert!(driver.find(&settings).is_some());
        assert_eq!(driver.find(&window).is_some(), is_near && has_windows);
        driver.press("escape");
        driver.wait(Duration::from_secs(1));
    }
    driver.right_click(&header);
    driver.wait(Duration::from_secs(1));
    let order = [
        settings.clone(),
        window.clone(),
        names::open_project_folder(&key),
        names::remove_project(&key),
    ];
    let tops = order.map(|name| driver.find(&name).unwrap().top());
    assert!(tops.is_sorted(), "{tops:?}");
    driver.click(&settings);
    driver.wait(Duration::from_secs(1));
    let wanted = [ListEvent::OpenProjectSettings(home)];
    assert_eq!(events(&mut driver, &app), wanted);
    driver.right_click(&header);
    driver.wait(Duration::from_secs(1));
    driver.click(&window);
    assert!(matches!(
        &events(&mut driver, &app)[..],
        [ListEvent::OpenWindow(folder)] if folder.starts_with('/')
    ));
}

fn begin_to_rename(driver: &mut Driver, key: &WorkspaceKey) {
    driver.right_click(&names::row(key));
    driver.wait(Duration::from_secs(1));
    driver.click(&names::menu_item("rename", key));
    // There is another row where the item was, and the card beside it would hear Escape first.
    driver.hover(&names::rename_field(key));
    driver.wait(Duration::from_secs(1));
}

#[test]
fn a_title_is_written_in_its_row() {
    let (mut driver, app) = started(&look("projects"));
    let key = workspace("w10");
    let (row, title) = (names::row(&key), names::title(&key));
    let (field, before) = (names::rename_field(&key), driver.find(&row));
    let place = driver.find(&title).unwrap();

    begin_to_rename(&mut driver, &key);
    assert!(driver.has_focus(&field));
    assert_eq!(driver.find(&title), None);
    assert_eq!(driver.find(&row), before, "nothing moves");
    let own = driver.find(&names::TITLE_PLACE).unwrap();
    assert_eq!((own.origin, own.size.height), (place.origin, px(20.)));

    driver.press("escape");
    assert!(driver.find(&title).is_some());
    assert_eq!(events(&mut driver, &app), []);

    // A press elsewhere is as good as Return, and what is as before is not saved.
    begin_to_rename(&mut driver, &key);
    driver.click(&names::LIST);
    driver.wait(FRAME);
    assert!(driver.find(&title).is_some());

    begin_to_rename(&mut driver, &key);
    driver.type_text("new");
    driver.press("enter");
    driver.wait(FRAME);
    let renamed: Vec<_> = events(&mut driver, &app)
        .into_iter()
        .filter(|event| matches!(event, ListEvent::Rename(..)))
        .collect();
    assert_eq!(renamed, [ListEvent::Rename(key, "new".into())]);
    assert!(driver.find(&field).is_some(), "it waits for the daemon");
}

/// The daemon says what somebody else did to the title, and what became of ours.
#[test]
fn a_title_from_elsewhere_does_not_end_the_writing_of_another() {
    let (mut driver, app) = started(&look("projects"));
    let key = workspace("w10");
    let (title, field) = (names::title(&key), names::rename_field(&key));
    let entitle = |driver: &mut Driver, text: &str| {
        driver.update(|_, cx| app.update(cx, |app, cx| app.entitle("w10", text, cx)));
        driver.wait(FRAME);
    };
    let accept = |driver: &mut Driver, text: &str| {
        driver.update(|_, cx| {
            let view = app.read(cx).view.clone();
            view.update(cx, |view, cx| {
                view.renamed(&key, Some(Some(text.into())), cx);
            });
        });
        driver.wait(FRAME);
    };
    let renamed = |driver: &mut Driver| {
        let mut all = events(driver, &app);
        all.retain(|event| matches!(event, ListEvent::Rename(..)));
        all
    };

    // Nothing was written, so the title of the other one stays.
    begin_to_rename(&mut driver, &key);
    entitle(&mut driver, "elsewhere");
    assert!(driver.has_focus(&field));
    driver.click(&names::LIST);
    driver.wait(FRAME);
    assert!(driver.find(&title).is_some());
    assert_eq!(renamed(&mut driver), []);

    // The same title as that of the other one: nothing more comes.
    begin_to_rename(&mut driver, &key);
    entitle(&mut driver, "same");
    driver.type_text("same");
    driver.press("enter");
    driver.wait(FRAME);
    if driver.find(&field).is_some() {
        accept(&mut driver, "same");
    }
    assert!(driver.find(&title).is_some());

    // Another title arrives before the answer, and ours after it.
    renamed(&mut driver);
    begin_to_rename(&mut driver, &key);
    driver.type_text("ours");
    driver.press("enter");
    assert_eq!(
        renamed(&mut driver),
        [ListEvent::Rename(key.clone(), "ours".into())]
    );
    entitle(&mut driver, "theirs");
    accept(&mut driver, "ours");
    assert!(driver.find(&field).is_some(), "ours is still to come");
    entitle(&mut driver, "ours");
    assert!(driver.find(&title).is_some());

    // A later one takes the place of ours.
    begin_to_rename(&mut driver, &key);
    driver.type_text("lost");
    driver.press("enter");
    accept(&mut driver, "lost");
    assert!(driver.find(&field).is_some());
    entitle(&mut driver, "later");
    assert!(driver.find(&title).is_some());
    begin_to_rename(&mut driver, &key);
    assert!(driver.has_focus(&field));
}

#[test]
fn a_card_beside_a_row_tells_more() {
    let (mut driver, app) = started(&look("card"));
    let (own, other) = (names::row(&workspace("w4")), names::row(&workspace("w5")));
    assert_eq!(driver.find(&names::CARD), None);
    point_at(&mut driver, "w4");
    let card = driver.find(&names::CARD).unwrap();

    // The mouse can go over to it, also through the space between them.
    let gap = card.origin - point(px(2.), px(-150.));
    driver.move_mouse(gap);
    driver.wait(Duration::from_secs(1));
    assert!(driver.find(&names::CARD).is_some());

    driver.click(&names::CARD_CHECKS);
    driver.click(&names::CARD_CHANGE);
    let url = "https://github.com/owner/alpha/pull/7";
    let wanted = [format!("{url}/checks"), url.into()].map(ListEvent::OpenPage);
    assert_eq!(events(&mut driver, &app), wanted);
    let heard = driver.heard(&names::CARD_CHECKS).unwrap();
    assert_eq!(heard.label.as_deref(), Some("Checks, Passed: 1, Failed: 1"));

    // It goes a little after the mouse.
    driver.move_mouse(card.bottom_right() + point(px(50.), px(50.)));
    driver.wait(Duration::from_millis(90));
    assert!(driver.find(&names::CARD).is_some());
    driver.wait(Duration::from_millis(20));
    driver.wait(Duration::from_millis(90));
    assert_eq!(driver.find(&names::CARD), None);

    // Only the last one stays.
    driver.hover(&own);
    driver.hover(&other);
    driver.wait(Duration::from_millis(100));
    let card = driver.find(&names::CARD).unwrap();
    assert_eq!(card.top(), driver.find(&other).unwrap().top());
    assert_eq!(events(&mut driver, &app), []);
}

#[test]
fn the_card_copies_the_branch_and_the_whole_folder() {
    let (mut driver, app) = started(&look("card"));
    point_at(&mut driver, "w4");
    for (name, text) in [
        (names::CARD_BRANCH, "failing"),
        (names::CARD_FOLDER, "/work/w4"),
    ] {
        driver.click(&name);
        let copied = driver.update(|_, cx| cx.read_from_clipboard());
        assert_eq!(copied.unwrap().text().as_deref(), Some(text));
    }
    assert_eq!(events(&mut driver, &app), []);
}

#[test]
fn the_card_goes_when_something_else_happens() {
    let (mut driver, app) = started(&look("card"));
    let own = workspace("w4");
    let fade = Duration::from_millis(100);
    point_at(&mut driver, "w4");
    driver.press("escape");
    driver.wait(fade);
    assert_eq!(driver.find(&names::CARD), None);
    let row = driver.find(&names::row(&own)).unwrap();
    driver.move_mouse(row.center() + point(px(9.), px(0.)));
    driver.wait(fade);
    assert_eq!(driver.find(&names::CARD), None, "the mouse did not leave");

    point_at(&mut driver, "w5");
    driver.right_click(&names::row(&workspace("w5")));
    driver.wait(FRAME);
    assert_eq!(driver.find(&names::CARD), None, "its menu is open");
    driver.press("escape");
    driver.wait(Duration::from_secs(1));

    driver.move_mouse(row.bottom_right() + point(px(200.), px(0.)));
    point_at(&mut driver, "w4");
    // The other row had the keyboard after its menu, and so its card.
    driver.wait(fade);
    assert!(driver.find(&names::CARD).is_some());
    driver.update(|_, cx| {
        app.update(cx, |app, cx| {
            app.archiving.insert("w4".into());
            app.show(cx);
        });
    });
    driver.wait(FRAME);
    assert_eq!(driver.find(&names::CARD), None, "{own:?} is archived");
}

#[test]
fn a_phone_has_no_card() {
    let (mut driver, _app) = started(&look("projects-phone"));
    point_at(&mut driver, "w4");
    assert_eq!(driver.find(&names::CARD), None);
}

#[test]
fn a_card_stays_in_the_window() {
    let look = look("card-at-the-end");
    let (mut driver, _app) = started(&look);
    driver.click(&names::PINNED_HEADER);
    driver.wait(Duration::from_secs(1));
    point_at(&mut driver, "w11");
    let card = driver.find(&names::CARD).unwrap();
    assert_eq!(card.bottom(), look.size().height - px(8.));
}

/// In Paseo, the margins between the parts count one after the other.
#[test]
fn the_shapes_of_a_list_that_loads_take_the_room_of_the_original() {
    let (mut driver, app) = started(&look("projects"));
    driver.update(|_, cx| {
        app.update(cx, |app, cx| {
            let mut list = app.list();
            list.is_starting = true;
            app.view.update(cx, |view, cx| view.show(list, None, cx));
        });
    });
    let header = 8. + 32. + 8.;
    let rows = 3. * 36. + 2. * 4.;
    let shapes = driver.find(&names::LOADING).expect("it loads");
    assert_eq!(shapes.size.height, px(8. + 3. * (header + rows + 8.) + 16.));
}
