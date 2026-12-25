//! What the list of workspaces shows, and in which order.

use paseo_ui::names as shell;
use paseo_ui::storage::storage;
use paseo_workspaces::{GroupKey, State};
use paseo_workspaces_view::names as list;
use serde_json::Value;

use super::{App, PHONE, WIDE, agents};

#[test]
fn what_the_list_shows_is_kept_for_the_next_start() {
    for size in [WIDE, PHONE] {
        let mut app = App::open(size);
        app.tell_able(agents());
        if size == PHONE {
            app.driver.click(&shell::MENU_BUTTON);
            app.settle();
        }
        let group = list::group(&GroupKey::State(State::Done));
        assert!(!app.is_there(&group));
        app.driver.click(&shell::SIDEBAR_DISPLAY);
        app.settle();
        app.driver.click(&list::DISPLAY_GROUPING);
        app.settle();
        app.driver.click(&list::grouping("status"));
        app.settle();
        assert!(!app.is_there(&list::DISPLAY), "a choice closes it");
        assert!(app.is_there(&group));
        let kept = app.driver.update(|_, cx| storage(cx).read("sidebar-view"));
        let kept: Value = serde_json::from_str(&kept.unwrap()).unwrap();
        assert_eq!(kept["state"]["groupMode"], "status");

        app.driver.click(&shell::SIDEBAR_DISPLAY);
        app.settle();
        assert!(!app.is_there(&list::DISPLAY_SORT), "states have one order");
    }
}
