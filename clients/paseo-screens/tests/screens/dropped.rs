//! Files that are dropped on a terminal.

use std::path::PathBuf;

use paseo_ui::names::DROP_BACKDROP;

use super::*;

fn terminal_of(is_near: bool) -> App {
    let mut app = with_terminal();
    let mut told = App::told(vec![], true);
    told.workspaces.opens_folders = is_near;
    app.follow(told);
    app.asked.take();
    app
}

impl App {
    fn drop_on_terminal(&mut self, paths: Vec<PathBuf>) {
        let at = self.place(&SURFACE).center();
        self.driver.drag_files(paths, at);
        self.driver.wait(WHILE);
        assert!(self.is_there(&DROP_BACKDROP));
        self.driver.drop_files(at);
    }
}

#[test]
fn a_daemon_on_this_device_gets_only_the_paths() {
    let mut app = terminal_of(true);
    let paths = ["/made up/a.png", "/made/it's"].map(PathBuf::from);
    app.drop_on_terminal(paths.into());
    // Unlike after a file that was sent, there is no space at the end.
    assert_eq!(sent_files(&app), [r"type t '/made up/a.png' '/made/it\'s'"]);
    assert!(!app.is_there(&TOAST));
    app.driver.wait(WHILE * 2);
    assert!(!app.is_there(&DROP_BACKDROP));
    app.driver.type_text("x");
    assert_eq!(app.asked.take(), ["type t x"]);
}

#[test]
fn any_other_daemon_gets_the_files() {
    let files = Files::new("terminal", &["my pic.png", "a.txt"]);
    let mut app = terminal_of(false);
    app.drop_on_terminal(files.paths(&["my pic.png", "a.txt"]).unwrap());
    let picture = "send File(my_pic.png, image/png, 62 bytes)";
    let text = "send File(a.txt, application/octet-stream, 62 bytes)";
    assert_eq!(sent_files(&app), [picture]);
    assert!(app.is_there(&names::FILE_UPLOADING));
    app.driver.wait(WHILE);
    assert_eq!(sent_files(&app), ["type t '/kept/my_pic.png' ", text]);
    app.driver.wait(WHILE);
    assert_eq!(sent_files(&app), ["type t '/kept/a.txt' "]);
    assert!(!app.is_there(&names::FILE_UPLOADING));
    assert!(app.is_there(&TOAST));
}

#[test]
fn one_that_cannot_be_read_does_not_keep_the_others() {
    let files = Files::new("terminal-gone", &["a.txt"]);
    let mut app = terminal_of(false);
    app.drop_on_terminal(files.paths(&["gone", "a.txt"]).unwrap());
    app.driver.wait(WHILE);
    assert!(app.is_there(&TOAST));
    app.driver.wait(WHILE);
    assert_eq!(sent_files(&app).last().unwrap(), "type t '/kept/a.txt' ");
}

#[test]
fn nothing_can_be_dropped_while_the_host_is_away() {
    let mut app = terminal_of(false);
    let at = app.place(&SURFACE).center();
    app.tell_while(vec![], false);
    app.driver.drag_files(vec!["/a".into()], at);
    app.driver.wait(WHILE);
    assert!(!app.is_there(&DROP_BACKDROP));
}
