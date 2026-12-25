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
