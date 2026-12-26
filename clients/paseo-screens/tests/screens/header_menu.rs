//! The menu beside the title of a workspace.

use std::time::Duration;

use paseo_client::directory::Workspaces;
use paseo_ui::names::Name;
use paseo_ui::toast::TOAST;
use paseo_workspaces_view::names as list;

use super::{App, WIDE, row};

#[test]
fn the_folder_and_the_branch_of_a_workspace_can_be_copied() {
    let mut told = App::told(vec![], true);
    let all = std::mem::take(&mut told.directory.workspaces);
    let own = all.iter().cloned().map(|mut own| {
        own.workspace_directory = Some("/here".into());
        own.branch = Some(Some("feature".into()));
        own
    });
    told.directory.workspaces = Workspaces::new(all.projects().cloned(), own);
    let mut app = App::open(WIDE);
    app.follow(told);
    app.driver.click(&row("one"));
    let mut copied = |item: &Name| {
        app.driver.click(&list::HEADER_MENU_BUTTON);
        app.driver.click(item);
        app.driver.wait(Duration::ZERO);
        assert!(app.is_there(&TOAST));
        let copied = app.driver.update(|_, cx| cx.read_from_clipboard());
        copied.and_then(|item| item.text())
    };
    assert_eq!(copied(&list::COPY_FOLDER).as_deref(), Some("/here"));
    assert_eq!(copied(&list::COPY_BRANCH).as_deref(), Some("feature"));
}
