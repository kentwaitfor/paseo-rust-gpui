//! What the list of workspaces shows, and in which order.

use paseo_ui::names as shell;
use paseo_ui::shell::Shell;
use paseo_ui::storage::storage;
use paseo_workspaces::{GroupKey, State};
use paseo_workspaces_view::names as list;
use serde_json::Value;

use super::{App, PHONE, WIDE, agents};

#[test]
fn what_the_list_shows_is_kept_for_the_next_start() {
    // For the button at the top of the sidebar.
    let shows_open = |app: &mut App| {
        let shell = |window: &mut gpui::Window, _: &mut gpui::App| window.root::<Shell>().flatten();
        let shell = app.driver.update(shell).expect("the window shows it");
        (app.driver).update(|_, cx| shell.read(cx).is_display_open())
    };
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
        assert!(shows_open(&mut app));
        app.driver.click(&list::DISPLAY_GROUPING);
        app.settle();
        app.driver.click(&list::grouping("status"));
        app.settle();
        assert!(!app.is_there(&list::DISPLAY), "a choice closes it");
        assert!(!shows_open(&mut app));
        assert!(app.is_there(&group));
        let kept = app.driver.update(|_, cx| storage(cx).read("sidebar-view"));
        let kept: Value = serde_json::from_str(&kept.unwrap()).unwrap();
        assert_eq!(kept["state"]["groupMode"], "status");

        app.driver.click(&shell::SIDEBAR_DISPLAY);
        app.settle();
        assert!(!app.is_there(&list::DISPLAY_SORT), "states have one order");
    }
}
