//! What opens in a pane at the side.

use std::rc::Rc;
use std::time::Duration;

use paseo_changes_view::names as changes;
use paseo_files_view::names as file;
use paseo_screens::{Beside, Reading};
use paseo_ui::names::{self as shell, Name};
use paseo_ui::tree::pressed;
use paseo_workspaces::{ExplorerView, Subject};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::explorer::{beside, explorer_tab, sees_changes};
use super::files::file_tab;
use super::panes::{left, right};
use super::subagents::{child, inside};
use super::{App, WIDE, agent_tab};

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
    let tab = list::tab(&Subject::Changes);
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
