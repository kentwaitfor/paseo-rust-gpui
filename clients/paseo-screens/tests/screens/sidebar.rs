//! The list of many workspaces in the sidebar.

use gpui::{Pixels, PlatformInput, ScrollDelta, ScrollEvent, point, px, size};
use paseo_ui::names as shell;
use paseo_workspaces::{GroupKey, ProjectKey};
use paseo_workspaces_view::names as list;

use super::{App, agents, directory_with, row};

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
