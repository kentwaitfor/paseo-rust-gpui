//! What opens in a pane at the side.

use std::rc::Rc;
use std::time::Duration;

use paseo_changes_view::names as changes;
use paseo_files_view::names as file;
use paseo_new_tab_view::names as new_tab;
use paseo_screens::{Beside, Reading};
use paseo_ui::names::{self as shell, Name};
use paseo_ui::tree::pressed;
use paseo_workspaces::{ExplorerView, Launch, Subject};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::explorer::{beside, explorer_tab, sees_changes};
use super::files::file_tab;
use super::panes::{left, right};
use super::subagents::{child, inside};
use super::{App, WIDE, agent_tab, agents};

impl App {
    fn prefer(&mut self, beside: Beside) {
        let reading = Reading {
            beside,
            ..Reading::default()
        };
        self.driver.update(|_, cx| reading.set(cx));
        self.wait();
    }

    fn wait(&mut self) {
        self.driver.wait(Duration::from_millis(500));
    }

    fn has_side(&mut self) -> bool {
        self.is_there(&right())
    }

    fn is_within(&mut self, pane: &Name, tab: &Name) -> bool {
        let tab = self.place(tab).center();
        self.place(pane).contains(&tab)
    }

    fn open_to_side(&mut self, row: &Name) {
        self.driver.right_click(&pressed(row));
        self.driver.click(&Name::of(row.as_str(), "open-to-side"));
        self.wait();
    }
}

/// The files of "one", in the explorer.
fn sees_files() -> App {
    let mut app = beside(WIDE);
    app.driver.click(&shell::EXPLORER_TOGGLE);
    app.driver.click(&explorer_tab(ExplorerView::Files));
    app.wait();
    app
}

#[test]
fn files_open_at_the_side_if_the_user_chose_that() {
    let mut app = sees_files();
    app.prefer(Beside {
        explorer_files: true,
        ..Beside::default()
    });
    app.driver.click(&pressed(&file::row(1)));
    app.wait();
    assert!(app.is_within(&right(), &file_tab("a.rs")));

    // The next one takes its place there.
    app.driver.click(&pressed(&file::row(0)));
    app.wait();
    app.driver.click(&pressed(&file::row(2)));
    app.wait();
    assert!(app.is_within(&right(), &file_tab("src/a.rs")));
    assert!(!app.is_there(&file_tab("a.rs")));
}

#[test]
fn the_menu_of_a_file_moves_it_to_the_side() {
    let mut app = sees_files();
    app.driver.click(&pressed(&file::row(1)));
    app.wait();
    assert!(!app.has_side());
    app.open_to_side(&file::row(1));
    assert!(app.is_within(&right(), &file_tab("a.rs")));
    // A folder can't be there.
    app.driver.right_click(&pressed(&file::row(0)));
    let item = Name::of(file::row(0).as_str(), "open-to-side");
    assert!(!app.is_there(&item));
}

#[test]
fn changes_open_at_the_side_once_or_always() {
    let tab = list::tab(&Subject::CHANGES);
    let mut app = sees_changes(&Rc::default());
    app.open_to_side(&changes::file(0));
    assert!(app.is_within(&right(), &tab));

    let mut app = sees_changes(&Rc::default());
    app.prefer(Beside {
        changes: true,
        ..Beside::default()
    });
    app.driver.click(&pressed(&changes::file(0)));
    app.wait();
    assert!(app.is_within(&right(), &tab));
}

#[test]
fn what_an_agent_started_opens_beside_its_chat() {
    let agents = vec![child("b", "one", &json!({ "model": "fast" }))];
    let mut app = App::with_children(agents, vec![inside("in", "running")]);
    app.prefer(Beside {
        subagents: true,
        ..Beside::default()
    });
    app.driver.click(&list::SUBAGENTS);
    app.wait();
    app.driver.click(&Name::of(list::SUBAGENT, "b"));
    app.wait();
    assert!(app.is_within(&right(), &agent_tab("b")));
    assert!(app.is_within(&left(), &agent_tab("a")));
}

#[test]
fn each_choice_of_the_diff_opens_another() {
    let numbered = |number: u32| Name::of("workspace-tab", format_args!("working_diff_{number}"));
    let kept = Rc::default();
    let mut app = sees_changes(&kept);
    app.look_away();
    let first = list::tab(&Subject::CHANGES);
    for _ in 0..2 {
        app.driver.click(&list::NEW_TAB);
        app.driver.click(&list::NEW_DIFF);
        app.wait();
    }
    assert!(app.is_there(&first));
    assert!(app.is_there(&numbered(2)));

    // A new tab becomes one as well.
    app.driver.click(&list::SPLIT_MENU_BUTTON);
    app.driver.click(&list::SPLIT_RIGHT);
    app.wait();
    app.driver.click(&new_tab::launch(Launch::Diff));
    app.wait();
    assert!(app.is_within(&right(), &numbered(3)));
    assert!(!app.is_there(&new_tab::PAGE));

    // The list of changes leads to the first one.
    app.driver.click(&pressed(&changes::file(0)));
    app.wait();
    assert!(!app.is_there(&numbered(4)));
    assert!(app.is_within(&left(), &first));
    drop(app);

    let mut app = App::open_again(WIDE, &kept);
    app.tell_files(agents(), true);
    app.wait();
    assert!(app.is_there(&first) && app.is_there(&numbered(2)));
    assert!(app.is_within(&right(), &numbered(3)));
    app.driver.hover(&first);
    app.driver.click(&list::close_tab(&Subject::CHANGES));
    app.wait();
    assert!(!app.is_there(&first));
    assert!(app.is_there(&numbered(2)) && app.is_there(&numbered(3)));
}
