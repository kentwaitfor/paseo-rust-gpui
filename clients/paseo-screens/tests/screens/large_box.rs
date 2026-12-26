//! A message box that takes the place of all that is around it.

use paseo_workspaces_view::new_workspace::names as fields;

use super::*;

pub(super) fn write_lines(app: &mut App) {
    app.driver.click(&composer::TEXT);
    app.driver.press("shift-enter shift-enter shift-enter");
}

fn is_whole(app: &mut App) -> bool {
    let large = app.driver.find(&composer::LARGE);
    large.is_some_and(|large| large.size == PHONE && large.origin == gpui::Point::default())
}

#[test]
fn a_large_box_covers_a_chat_on_a_phone_and_its_header() {
    let mut app = App::open_chat(Turn::Open(OpenTurn::default()));
    app.driver.resize(PHONE);
    write_lines(&mut app);
    app.driver.click(&composer::ENLARGE);
    assert!(is_whole(&mut app));
    assert!(!app.is_there(&shell::HEADER));

    app.asked.take();
    app.driver.press("escape");
    assert!(app.asked.take().is_empty(), "the agent goes on");
    assert!(!app.is_there(&composer::LARGE));
    assert!(app.is_there(&shell::HEADER));
    app.driver.press("escape");
    assert_eq!(app.asked.take(), ["stop a"]);
}

#[test]
fn a_wide_window_keeps_its_header_over_a_large_box() {
    let mut app = App::open_chat(Turn::default());
    let wide = app.driver.update(|window, _| window.viewport_size());
    app.driver.resize(PHONE);
    write_lines(&mut app);
    app.driver.click(&composer::ENLARGE);
    app.driver.resize(wide);
    assert!(app.is_there(&composer::LARGE));
    assert!(app.is_there(&shell::HEADER));
}

#[test]
fn a_large_box_covers_the_page_for_a_new_workspace() {
    let mut app = new_workspace::open_page(PHONE);
    write_lines(&mut app);
    assert!(app.is_there(&fields::PROJECT));
    app.driver.click(&composer::ENLARGE);
    assert!(is_whole(&mut app));
    assert!(!app.is_there(&shell::HEADER));
    app.driver.press("escape");
    assert!(app.is_there(&fields::PROJECT));
    assert!(app.is_there(&shell::HEADER));
}
