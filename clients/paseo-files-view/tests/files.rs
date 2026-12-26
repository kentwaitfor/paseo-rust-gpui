//! Uses the files as a person would, without a window and with a daemon that is made up.

mod daemon;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use daemon::Daemon;
use gpui::{Context, Entity, Window, px, size};
use paseo_files::{Change, Entry, Found, Kind, Link, Preferences, Sort, parent};
use paseo_files_view::{Files, FilesEvent, names};
use paseo_ui::driver::Driver;
use paseo_ui::file_menu::{FileAction, Offers};
use paseo_ui::names::Name;
use paseo_ui::question;
use paseo_ui::theme::Preference;
use paseo_ui::tree::pressed;

struct Person {
    driver: Driver,
    daemon: Entity<Daemon>,
}

/// Paths of folders end with a `/`.
fn disk(paths: &[&str]) -> HashMap<String, Vec<Entry>> {
    let mut disk = HashMap::from([(".".to_owned(), vec![])]);
    for path in paths {
        let kind = match path.ends_with('/') {
            true => Kind::Folder,
            false => Kind::File,
        };
        let path = path.trim_end_matches('/');
        let entry = Entry {
            name: path.rsplit('/').next().expect("a name").into(),
            path: path.into(),
            kind,
            size: 0,
            modified: 0,
        };
        let folder = parent(path).to_owned();
        disk.entry(folder).or_default().push(entry);
    }
    disk
}

const PATHS: [&str; 6] = [
    "src/",
    "src/deep/",
    "src/a.rs",
    "src/b.rs",
    ".env",
    "readme.md",
];

impl Person {
    fn waiting(paths: &[&str]) -> Self {
        use FileAction as A;
        let made = Rc::new(RefCell::new(None));
        let out = made.clone();
        let disk = disk(paths);
        let driver = Driver::open(size(px(1000.), px(700.)), Preference::Auto, |window, cx| {
            let offers = Offers {
                actions: vec![
                    A::NewFile,
                    A::NewFolder,
                    A::Open,
                    A::OpenToSide,
                    A::CopyPath,
                    A::Rename,
                    A::Duplicate,
                    A::Delete,
                ],
                ..Offers::default()
            };
            out.replace(Some(cx.entity()));
            Daemon::new(disk, offers, window, cx)
        });
        let daemon = made.take().expect("it was made");
        Self { driver, daemon }
    }

    fn with(paths: &[&str]) -> Self {
        let mut person = Self::waiting(paths);
        person.change(Daemon::connect);
        person.heard();
        person
    }

    fn change<R>(
        &mut self,
        change: impl FnOnce(&mut Daemon, &mut Window, &mut Context<Daemon>) -> R,
    ) -> R {
        let daemon = self.daemon.clone();
        let made = self
            .driver
            .update(|window, cx| daemon.update(cx, |daemon, cx| change(daemon, window, cx)));
        self.driver.wait(Duration::from_millis(20));
        made
    }

    fn files<R>(
        &mut self,
        change: impl FnOnce(&mut Files, &mut Window, &mut Context<Files>) -> R,
    ) -> R {
        self.change(|daemon, window, cx| {
            let files = daemon.files.clone();
            files.update(cx, |files, cx| change(files, window, cx))
        })
    }

    fn heard(&mut self) -> Vec<FilesEvent> {
        self.change(|daemon, _, _| std::mem::take(&mut daemon.heard))
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn label(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }

    /// The names in the rows, from the top.
    fn rows(&mut self) -> Vec<String> {
        (0..40)
            .map_while(|at| self.label(&pressed(&names::row(at))))
            .collect()
    }

    /// The name in the row that is selected.
    fn selected(&mut self) -> Option<String> {
        let rows = (0..40).map(|at| pressed(&names::row(at)));
        let mut heard = rows.map_while(|row| self.driver.heard(&row));
        heard.find(|row| row.is_selected)?.label
    }

    /// Writes a name in place of the one that is there.
    fn names(&mut self, name: &str, key: &str) {
        self.driver.press("secondary-a");
        self.write(name);
        self.driver.press(key);
        self.driver.wait(Duration::from_millis(20));
    }

    /// Writes into the search, and lets the daemon find these.
    fn finds(&mut self, text: &str, found: &[(&str, Kind)]) {
        let found = found.iter().map(|(path, kind)| Found {
            path: (*path).into(),
            kind: *kind,
        });
        let found = found.collect();
        self.change(|daemon, _, _| daemon.found = found);
        self.click(&names::SEARCH);
        self.write(text);
        self.driver.wait(Duration::from_millis(200));
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(20));
    }

    /// Opens or closes the folder in a row, or opens the file there.
    fn press(&mut self, row: usize) {
        self.click(&pressed(&names::row(row)));
    }

    fn choose(&mut self, row: &Name, action: &'static str) {
        let place = if self.sees(&pressed(row)) {
            pressed(row)
        } else {
            row.clone()
        };
        self.driver.right_click(&place);
        self.driver.wait(Duration::from_millis(400));
        self.driver.click(&Name::of(row.as_str(), action));
        self.driver.wait(Duration::from_millis(400));
    }

    fn answer(&mut self, button: &Name) {
        self.driver.click(button);
        self.driver.wait(Duration::from_millis(20));
    }

    fn write(&mut self, text: &str) {
        self.driver.type_text(text);
        self.driver.wait(Duration::from_millis(20));
    }
}

#[test]
fn folders_open_and_close_and_files_are_opened_elsewhere() {
    let mut person = Person::with(&PATHS);
    assert_eq!(person.rows(), ["src", ".env", "readme.md"]);
    person.press(0);
    assert_eq!(
        person.rows(),
        ["src", "deep", "a.rs", "b.rs", ".env", "readme.md"]
    );
    let opened = FilesEvent::Opened([".".into(), "src".into()].into());
    assert!(person.heard().contains(&opened));
    person.press(2);
    assert_eq!(person.heard(), [FilesEvent::Open("src/a.rs".into())]);
    person.press(0);
    assert_eq!(person.rows(), ["src", ".env", "readme.md"]);
}

#[test]
fn a_new_file_gets_a_name_and_is_opened() {
    let mut person = Person::with(&PATHS);
    person.choose(&names::row(0), "new-file");
    assert!(person.driver.has_focus(&names::NAME));
    person.write("new.rs");
    person.driver.press("enter");
    person.driver.wait(Duration::from_millis(20));
    let created = Change::Create {
        folder: "src".into(),
        name: "new.rs".into(),
        kind: Kind::File,
    };
    let heard = person.heard();
    assert!(heard.contains(&FilesEvent::Change(created)), "{heard:?}");
    assert!(
        heard.contains(&FilesEvent::Open("src/new.rs".into())),
        "{heard:?}"
    );
    assert!(person.rows().contains(&"new.rs".into()));
    assert!(!person.sees(&names::NAME));
}

#[test]
fn escape_and_an_empty_name_change_nothing() {
    let mut person = Person::with(&PATHS);
    person.click(&names::NEW_FOLDER);
    person.write("half");
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(20));
    assert!(!person.sees(&names::NAME));
    person.click(&names::NEW_FILE);
    assert!(person.sees(&names::NAME));
    person.driver.press("enter");
    person.driver.wait(Duration::from_millis(20));
    assert!(!person.sees(&names::NAME));
    let heard = person.heard();
    let changes = |event: &FilesEvent| matches!(event, FilesEvent::Change(_));
    assert!(!heard.iter().any(changes), "{heard:?}");
}

#[test]
fn a_name_is_finished_when_a_person_goes_elsewhere() {
    let mut person = Person::with(&PATHS);
    person.choose(&names::row(2), "rename");
    assert_eq!(
        person.driver.heard(&names::NAME).and_then(|own| own.value),
        Some("readme.md".into())
    );
    person.write("about.md");
    person.driver.click(&names::SEARCH);
    person.driver.wait(Duration::from_millis(20));
    assert_eq!(person.rows(), ["src", ".env", "about.md"]);
}

#[test]
fn deleting_is_asked_about_first() {
    let mut person = Person::with(&PATHS);
    person.choose(&names::row(1), "delete");
    person.answer(&question::NO);
    assert_eq!(person.rows().len(), 3);
    person.choose(&names::row(1), "delete");
    person.answer(&question::YES);
    assert_eq!(person.rows(), ["src", "readme.md"]);
}

#[test]
fn a_finger_that_rests_opens_the_menu() {
    let mut person = Person::with(&PATHS);
    let item = |row: &Name, action| Name::of(row.as_str(), action);
    let row = names::row(2);
    person.driver.rest(&pressed(&row));
    person.driver.wait(Duration::from_millis(400));
    // The menu is still there after the finger was lifted, and the file was not opened.
    assert!(person.sees(&item(&row, "rename")));
    assert_eq!(person.heard(), []);
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));
    person.driver.rest(&names::TREE);
    person.driver.wait(Duration::from_millis(400));
    assert!(person.sees(&item(&names::EMPTY_AREA, "new-file")));
}

#[test]
fn the_menu_offers_what_makes_sense() {
    let mut person = Person::with(&PATHS);
    let item = |row: &Name, action| Name::of(row.as_str(), action);
    let row = names::row(0);
    person.driver.right_click(&pressed(&row));
    person.driver.wait(Duration::from_millis(400));
    assert!(person.sees(&item(&row, "rename")));
    assert!(!person.sees(&item(&row, "collapse-folder")));
    assert!(!person.sees(&item(&row, "open-to-side")));
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));

    // Below the rows is the folder of the workspace.
    person.driver.right_click(&names::TREE);
    person.driver.wait(Duration::from_millis(400));
    assert!(person.sees(&item(&names::EMPTY_AREA, "new-file")));
    assert!(!person.sees(&item(&names::EMPTY_AREA, "delete")));
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));

    let row = names::row(2);
    person.choose(&row, "copy-path");
    let wanted = FilesEvent::Wanted {
        action: FileAction::CopyPath,
        path: "readme.md".into(),
        kind: Kind::File,
    };
    assert_eq!(person.heard(), [wanted]);
}

#[test]
fn hidden_files_and_the_order_are_kept() {
    let mut person = Person::with(&PATHS);
    assert_eq!(
        person.label(&names::HIDDEN).as_deref(),
        Some("Hide hidden files")
    );
    person.click(&names::HIDDEN);
    assert_eq!(person.rows(), ["src", "readme.md"]);
    assert_eq!(
        person.label(&names::HIDDEN).as_deref(),
        Some("Show hidden files")
    );
    person.click(&names::SORT);
    let kept = |sort| {
        FilesEvent::Preferred(Preferences {
            sort,
            shows_hidden: false,
        })
    };
    assert_eq!(person.heard(), [kept(Sort::Name), kept(Sort::Modified)]);
    assert_eq!(person.label(&names::SORT).as_deref(), Some("Modified"));
}

#[test]
fn a_search_waits_until_a_person_stops_writing() {
    let mut person = Person::with(&PATHS);
    person.change(|daemon, _, _| {
        daemon.found = vec![Found {
            path: "src/deep".into(),
            kind: Kind::Folder,
        }];
    });
    person.click(&names::SEARCH);
    person.driver.type_text("de");
    person.driver.wait(Duration::from_millis(50));
    let asked = person.heard();
    // The first letter is asked for at once.
    assert_eq!(asked, [FilesEvent::Search("d".into())]);
    person.driver.type_text("e");
    person.driver.wait(Duration::from_millis(150));
    assert_eq!(person.heard(), [FilesEvent::Search("dee".into())]);
    assert!(person.sees(&names::found(0)) || person.sees(&pressed(&names::found(0))));

    // A folder is shown in the tree, and the search ends.
    person.click(&pressed(&names::found(0)));
    person.driver.wait(Duration::from_millis(100));
    assert!(!person.sees(&pressed(&names::found(0))));
    assert!(person.rows().contains(&"deep".into()));
}

#[test]
fn nothing_found_is_said() {
    let mut person = Person::with(&PATHS);
    person.click(&names::SEARCH);
    person.write("z");
    assert_eq!(
        person.label(&names::MESSAGE).as_deref(),
        Some("No matching files")
    );
    person.click(&names::SEARCH_CLEAR);
    assert_eq!(person.rows().len(), 3);
}

#[test]
fn a_folder_that_fails_can_be_left_and_tried_again() {
    let mut person = Person::with(&PATHS);
    person.change(|daemon, _, _| daemon.fails = Some("No permission".into()));
    person.press(0);
    assert_eq!(
        person.label(&names::MESSAGE).as_deref(),
        Some("No permission")
    );
    person.change(|daemon, _, _| daemon.fails = None);
    person.click(&names::RETRY);
    assert!(person.rows().contains(&"src".into()));
}

#[test]
fn it_says_what_it_waits_for() {
    let mut person = Person::waiting(&PATHS);
    assert_eq!(
        person.label(&names::MESSAGE).as_deref(),
        Some("Loading files...")
    );
    person.change(|daemon, window, cx| {
        daemon.is_slow = true;
        daemon.connect(window, cx);
    });
    person.change(Daemon::answer);
    assert_eq!(person.rows().len(), 3);
    let loading = Name::of(names::row(0).as_str(), "loading");
    person.press(0);
    assert!(person.sees(&loading));
    person.change(Daemon::answer);
    assert!(!person.sees(&loading));
    person.files(|files, window, cx| files.tell_link(Link::Offline, window, cx));
}

#[test]
fn a_file_far_down_is_scrolled_to() {
    let paths: Vec<_> = (100..200).map(|at| format!("file-{at}")).collect();
    let paths: Vec<_> = paths.iter().map(String::as_str).collect();
    let mut person = Person::with(&paths);
    assert!(!person.sees(&pressed(&names::row(80))));
    person.files(|files, window, cx| {
        let target = paseo_files::Target::Entry("file-180".into());
        files.reveal(target, window, cx);
    });
    person.driver.wait(Duration::from_millis(100));
    assert!(person.sees(&pressed(&names::row(80))));
}

#[test]
fn a_new_name_is_also_finished_with_tab() {
    let mut person = Person::with(&PATHS);
    person.click(&names::NEW_FOLDER);
    person.driver.press("tab");
    person.driver.wait(Duration::from_millis(20));
    assert!(!person.sees(&names::NAME));
    assert_eq!(person.heard(), []);
    person.click(&names::NEW_FOLDER);
    person.names("lib", "tab");
    assert!(person.rows().contains(&"lib".into()));
    // A folder is not opened anywhere.
    let opens = |event: &FilesEvent| matches!(event, FilesEvent::Open(_));
    assert!(!person.heard().iter().any(opens));
}

#[test]
fn a_new_file_goes_into_a_closed_folder() {
    let mut person = Person::with(&PATHS);
    person.press(0);
    person.choose(&names::row(1), "new-folder");
    person.names("deeper", "enter");
    assert_eq!(person.rows()[..3], ["src", "deep", "deeper"]);

    // It closes with all that is in it.
    person.choose(&names::row(0), "collapse-folder");
    assert_eq!(person.rows(), ["src", ".env", "readme.md"]);
    person.press(0);
    assert_eq!(person.rows()[..3], ["src", "deep", "a.rs"]);
}

#[test]
fn a_row_is_selected_by_both_buttons() {
    let mut person = Person::with(&PATHS);
    assert_eq!(person.selected(), None);
    person.press(0);
    person.press(0);
    assert_eq!(person.selected().as_deref(), Some("src"));
    person.driver.right_click(&pressed(&names::row(2)));
    person.driver.wait(Duration::from_millis(400));
    assert_eq!(person.selected().as_deref(), Some("readme.md"));
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));

    // A new name stays selected.
    person.press(0);
    person.choose(&names::row(0), "rename");
    person.names("code", "tab");
    assert_eq!(person.rows()[..3], ["code", ".env", "readme.md"]);
    assert_eq!(person.selected().as_deref(), Some("code"));
}

#[test]
fn what_the_daemon_refuses_is_said_and_changes_nothing() {
    let mut person = Person::with(&PATHS);
    let taken = "\"readme.md\" already exists";
    person.change(|daemon, _, _| daemon.refuses = Some(taken.into()));
    let complaint = FilesEvent::Complain(taken.into());
    let before = person.rows();
    person.click(&names::NEW_FILE);
    person.names("readme.md", "enter");
    assert_eq!(person.heard().last(), Some(&complaint));
    person.choose(&names::row(1), "rename");
    person.names("readme.md", "enter");
    assert_eq!(person.heard().last(), Some(&complaint));
    person.choose(&names::row(1), "delete");
    person.answer(&question::YES);
    assert_eq!(person.heard().last(), Some(&complaint));
    assert_eq!(person.rows(), before);
}

#[test]
fn a_copy_is_beside_what_was_copied() {
    let mut person = Person::with(&PATHS);
    person.choose(&names::row(2), "duplicate");
    let copied = FilesEvent::Change(Change::Duplicate("readme.md".into()));
    assert!(person.heard().contains(&copied));
    assert!(person.rows().contains(&"readme.md copy".into()));
    assert_eq!(person.selected().as_deref(), Some("readme.md copy"));
}

#[test]
fn an_older_daemon_changes_no_files() {
    let mut person = Person::with(&PATHS);
    person.files(|files, _, cx| {
        let offers = Offers {
            actions: vec![FileAction::Open, FileAction::CopyPath],
            ..Offers::default()
        };
        files.set_offers(offers, cx);
    });
    assert!(!person.sees(&names::NEW_FILE) && !person.sees(&names::NEW_FOLDER));
    let row = names::row(2);
    person.driver.right_click(&pressed(&row));
    person.driver.wait(Duration::from_millis(400));
    assert!(person.sees(&Name::of(row.as_str(), "copy-path")));
    for action in ["rename", "duplicate", "delete"] {
        assert!(!person.sees(&Name::of(row.as_str(), action)), "{action}");
    }
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));
    // There is no menu beside the rows then.
    person.driver.right_click(&names::TREE);
    person.driver.wait(Duration::from_millis(400));
    assert!(!person.sees(&Name::of(names::EMPTY_AREA.as_str(), "new-file")));
}

#[test]
fn a_refresh_shows_what_others_made() {
    let mut person = Person::with(&PATHS);
    person.press(0);
    person.press(0);
    let add = |person: &mut Person, name: &str| {
        let path = format!("src/{name}");
        let entry = disk(&[&path]).remove("src").expect("its folder");
        person.change(|daemon, _, _| daemon.disk.get_mut("src").unwrap().extend(entry));
        person.click(&names::REFRESH);
    };
    add(&mut person, "new.rs");
    person.press(0);
    assert!(person.rows().contains(&"new.rs".into()));
    add(&mut person, "next.rs");
    assert!(person.rows().contains(&"next.rs".into()));
}

#[test]
fn an_answer_for_a_folder_that_was_closed_is_not_kept() {
    let mut person = Person::with(&PATHS);
    person.change(|daemon, _, _| daemon.is_slow = true);
    person.press(0);
    person.press(0);
    person.click(&names::REFRESH);
    let entry = disk(&["src/late.rs"]).remove("src").expect("its folder");
    person.change(|daemon, _, _| daemon.disk.get_mut("src").unwrap().extend(entry));
    person.change(Daemon::answer);
    person.press(0);
    person.change(Daemon::answer);
    assert!(person.rows().contains(&"late.rs".into()));
}

#[test]
fn what_was_found_has_a_menu_of_its_own() {
    let mut person = Person::with(&PATHS);
    person.press(0);
    person.finds("b.rs", &[("src/b.rs", Kind::File)]);
    let row = names::found(0);
    let label = person.label(&pressed(&row));
    assert_eq!(label.as_deref(), Some("b.rs src"));
    person.driver.right_click(&pressed(&row));
    person.driver.wait(Duration::from_millis(400));
    for action in ["reveal-in-files", "copy-path", "rename", "delete"] {
        assert!(person.sees(&Name::of(row.as_str(), action)), "{action}");
    }
    assert!(!person.sees(&Name::of(row.as_str(), "new-file")));
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));
    person.heard();
    person.click(&pressed(&row));
    assert_eq!(person.heard(), [FilesEvent::Open("src/b.rs".into())]);

    // Escape brings the tree back as it was.
    person.click(&names::SEARCH);
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(50));
    assert_eq!(person.rows()[..3], ["src", "deep", "a.rs"]);

    person.press(0);
    person.finds("b.rs", &[("src/b.rs", Kind::File)]);
    person.choose(&row, "reveal-in-files");
    let text = person.driver.heard(&names::SEARCH).expect("the field");
    assert_eq!(text.value.unwrap_or_default(), "");
    assert_eq!(person.selected().as_deref(), Some("b.rs"));
}

#[test]
fn a_folder_that_was_found_is_selected_in_the_tree() {
    let mut person = Person::with(&PATHS);
    person.finds("deep", &[("src/deep", Kind::Folder)]);
    person.click(&pressed(&names::found(0)));
    person.driver.wait(Duration::from_millis(100));
    assert_eq!(person.selected().as_deref(), Some("deep"));
}

#[test]
fn what_was_found_is_renamed_and_deleted_in_the_list() {
    let mut person = Person::with(&PATHS);
    person.finds("readme", &[("readme.md", Kind::File)]);
    person.heard();
    let row = names::found(0);
    person.change(|daemon, _, _| {
        daemon.found = vec![Found {
            path: "readme-2.md".into(),
            kind: Kind::File,
        }];
    });
    person.choose(&row, "rename");
    person.names("readme-2.md", "enter");
    // It is searched again.
    assert!(
        person
            .heard()
            .contains(&FilesEvent::Search("readme".into()))
    );
    let label = person.label(&pressed(&row));
    assert_eq!(label.as_deref(), Some("readme-2.md"));
    person.change(|daemon, _, _| daemon.found.clear());
    person.choose(&row, "delete");
    person.answer(&question::YES);
    let message = person.label(&names::MESSAGE);
    assert_eq!(message.as_deref(), Some("No matching files"));
}

#[test]
fn it_loads_again_once_the_host_is_back() {
    let mut person = Person::waiting(&PATHS);
    person.files(|files, window, cx| files.tell_link(Link::Offline, window, cx));
    let message = person.label(&names::MESSAGE);
    assert_eq!(message.as_deref(), Some(paseo_files::DISCONNECTED));
    person.change(Daemon::connect);
    assert_eq!(person.rows().len(), 3);

    person.files(|files, window, cx| files.tell_link(Link::Offline, window, cx));
    person.finds("readme", &[("readme.md", Kind::File)]);
    person.heard();
    person.change(Daemon::connect);
    person.driver.wait(Duration::from_millis(200));
    assert!(
        person
            .heard()
            .contains(&FilesEvent::Search("readme".into()))
    );
    assert!(person.sees(&pressed(&names::found(0))));
}
