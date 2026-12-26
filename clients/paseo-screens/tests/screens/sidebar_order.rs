//! The order that somebody gave the sidebar by hand.

use paseo_ui::names as shell;
use paseo_ui::storage::storage;
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

use super::{App, WIDE, agents, row};

#[test]
fn an_order_made_by_hand_is_kept_for_the_next_start() {
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.driver.click(&shell::SIDEBAR_DISPLAY);
    app.settle();
    app.driver.click(&list::DISPLAY_SORT);
    app.settle();
    app.driver.click(&list::sort("manual"));
    app.settle();
    let places =
        |app: &mut App| ["one", "two"].map(|own| app.driver.find(&row(own)).unwrap().top());
    let [one, two] = places(&mut app);
    assert!(one < two);
    app.driver.drag_down(&row("one"), 60);
    app.settle();
    assert_eq!(places(&mut app), [two, one]);
    let kept = app
        .driver
        .update(|_, cx| storage(cx).read("sidebar-project-workspace-order"));
    let kept: Value = serde_json::from_str(&kept.unwrap()).unwrap();
    let own = &kept["state"]["workspaceOrderByProject"];
    let own: Vec<_> = own.as_object().unwrap().values().collect();
    assert_eq!(own, [&json!(["host:two", "host:one"])]);
}
