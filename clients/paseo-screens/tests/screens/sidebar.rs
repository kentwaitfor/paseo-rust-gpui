//! The list of many workspaces in the sidebar.

use gpui::{Pixels, PlatformInput, ScrollDelta, ScrollEvent, point, px, size};
use paseo_workspaces::{GroupKey, ProjectKey};

use super::*;

fn ids() -> Vec<String> {
    (10..40).map(|number| format!("w{number}")).collect()
}

fn open(app: &mut App) {
    let ids = ids();
    let ids: Vec<_> = ids.iter().map(String::as_str).collect();
    app.tell_able(agents());
    app.tell_all_of(directory_with(agents(), &ids));
    app.settle();
}

fn show_all(app: &mut App) {
    let project = ProjectKey(r#"["host","repo"]"#.into());
    app.driver
        .click(&list::group_more(&GroupKey::Project(project)));
    app.settle();
}

/// The rows from top to bottom, with their places.
fn rows(app: &mut App) -> Vec<(String, Pixels)> {
    let there = ids().into_iter().filter_map(|id| {
        let place = app.driver.find(&row(&id))?;
        Some((id, place.top()))
    });
    let mut there: Vec<_> = there.collect();
    there.sort_by(|(_, one), (_, other)| f32::from(*one).total_cmp(&f32::from(*other)));
    there
}

fn order(app: &mut App) -> Vec<String> {
    rows(app).into_iter().map(|(id, _)| id).collect()
}

/// Also in a window that is only just wide enough for a sidebar beside the rest.
#[test]
fn the_list_is_where_it_was_when_the_sidebar_opens_again() {
    for width in [1200., 769.] {
        let mut app = App::open(size(px(width), px(800.)));
        open(&mut app);
        show_all(&mut app);
        let before = rows(&mut app);
        let position = app.driver.find(&list::LIST).unwrap().center();
        app.driver.move_mouse(position);
        app.driver.update(|window, cx| {
            let event = PlatformInput::Scroll(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(-160.))),
                ..ScrollEvent::default()
            });
            window.dispatch_event(event, cx);
        });
        app.settle();
        let scrolled = rows(&mut app);
        assert_eq!(scrolled[0].1, before[0].1 - px(160.));
        app.driver.click(&shell::MENU_BUTTON);
        app.settle();
        app.driver.click(&shell::MENU_BUTTON);
        app.settle();
        assert_eq!(rows(&mut app), scrolled, "{width}");
    }
}

/// The open one is above the others while its own place is hidden. To hold another one opens that,
/// so the first goes back to its place, and what moves is only the held one.
#[test]
fn moving_a_row_leaves_the_hidden_one_that_was_open_at_its_place() {
    // All of them fit.
    let mut app = App::open(size(px(1200.), px(1600.)));
    open(&mut app);
    app.driver.click(&shell::SIDEBAR_DISPLAY);
    app.settle();
    app.driver.click(&list::DISPLAY_SORT);
    app.settle();
    app.driver.click(&list::sort("manual"));
    app.settle();
    show_all(&mut app);
    let all = order(&mut app);
    app.driver.click(&row(&all[9]));
    show_all(&mut app);
    let few = order(&mut app);
    assert_eq!(few[0], all[9]);
    assert_eq!(few[1..], all[..7]);

    app.driver.drag_down(&row(&all[0]), 50);
    app.settle();
    let moved = order(&mut app);
    assert_eq!(moved.len(), 7, "{moved:?}");
    assert_eq!(moved[..2], [all[1].clone(), all[0].clone()]);
    show_all(&mut app);
    let mut wanted = all;
    wanted.swap(0, 1);
    assert_eq!(order(&mut app), wanted);
}

/// Nothing may cut it off, because the daemon knows the project only with it.
#[test]
fn a_project_can_have_a_folder_that_ends_in_a_space() {
    let project = |folder: &str| {
        let name = folder.trim_start_matches("/work/");
        from(json!({
            "projectId": folder, "projectDisplayName": name, "projectRootPath": folder,
            "projectKind": "git", "projectCustomName": null,
        }))
    };
    let mut shown = directory_with(vec![], &[]);
    shown.workspaces = Workspaces::new([project("/work/repo"), project("/work/repo ")], []);
    let mut app = App::open(WIDE);
    app.follow(Told {
        directory: shown,
        ..App::told(vec![], true)
    });
    app.settle();
    for folder in ["/work/repo", "/work/repo "] {
        let project = ProjectKey(json!(["host", folder]).to_string());
        assert!(app.is_there(&list::first_workspace(&project)), "{folder:?}");
        let group = GroupKey::Project(project);
        assert!(app.is_there(&list::group_header(&group)), "{folder:?}");
    }
}

/// Both have the same files, but each has its own tabs.
#[test]
fn two_workspaces_of_a_folder_have_their_own_tabs() {
    let mut app = App::open(WIDE);
    let own = |id: &str, workspace: &str| agent(id, workspace, &json!({ "cwd": "/repo" }));
    app.tell_files(vec![own("a", "one"), own("c", "two")], true);
    for (workspace, own, other) in [("one", "a", "c"), ("two", "c", "a"), ("one", "a", "c")] {
        app.driver.click(&row(workspace));
        app.settle();
        assert!(app.is_there(&agent_tab(own)), "{workspace}");
        assert!(!app.is_there(&agent_tab(other)), "{workspace}");
    }
}

#[test]
fn a_draft_stays_while_the_window_gets_another_shape() {
    let mut app = App::open_chat(Turn::default());
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Not done");
    for (width, height, has_sidebar) in [
        (800., 1280., true),
        (480., 800., false),
        (1280., 800., true),
    ] {
        app.driver.resize(size(px(width), px(height)));
        app.settle();
        assert_eq!(app.is_there(&row("one")), has_sidebar, "{width}");
        assert!(app.is_there(&composer::TEXT), "{width}");
    }
    app.asked.take();
    app.driver.click(&composer::TEXT);
    app.driver.press("enter");
    app.driver.wait(Duration::ZERO);
    let asked = app.asked.take();
    assert!(
        asked.iter().any(|asked| asked.contains("Not done")),
        "{asked:?}"
    );
}
