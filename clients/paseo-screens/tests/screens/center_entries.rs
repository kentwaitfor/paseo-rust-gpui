//! What the actions and choices of the command center do.

use std::cell::Cell;
use std::rc::Rc;

use paseo_command_center::Tab;
use paseo_command_center_view::names as center;
use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};
use paseo_screens::Themes;
use paseo_settings::ThemeChoice;
use paseo_ui::names::Name;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::toast::TOAST;
use paseo_workspaces::Subject;
use paseo_workspaces_view::names as list;
use paseo_workspaces_view::new_workspace::names as fields;

use crate::center::{entry, with};
use crate::settings::open_settings;
use crate::{App, WIDE, agents, directory_in, row};

impl App {
    /// Opens it, and leaves it with what is found.
    fn look_for(&mut self, text: &str) {
        with(&mut self.driver, "k");
        self.driver.type_text(text);
        self.settle();
    }

    fn take_entry(&mut self, id: &str) {
        self.driver.click(&entry(id));
        self.settle();
        assert!(!self.is_open());
    }

    fn told_toast(&mut self) -> String {
        let toast = self.driver.heard(&TOAST).and_then(|toast| toast.label);
        toast.unwrap_or_default()
    }

    /// Lets the user choose a theme, starting with this one.
    fn with_themes(&mut self, first: ThemeChoice) -> Rc<Cell<ThemeChoice>> {
        fn tell(now: &Rc<Cell<ThemeChoice>>, cx: &mut gpui::App) {
            let own = now.clone();
            let choose = move |theme, _: &_, cx: &mut _| {
                own.set(theme);
                tell(&own, cx);
            };
            Themes::new(now.get(), choose).set(cx);
        }
        let now = Rc::new(Cell::new(first));
        self.driver.update(|_, cx| tell(&now, cx));
        now
    }
}

#[test]
fn it_opens_the_sheet_to_import_a_session() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.look_for("import");
    app.take_entry("root:import-session");
    assert!(app.is_there(&list::IMPORTING));
}

/// Also when the settings are in front.
#[test]
fn it_goes_home_to_the_page_for_a_new_workspace() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.driver.click(&row("one"));
    open_settings(&mut app);
    app.look_for("home");
    app.take_entry("root:home");
    assert!(app.is_there(&fields::PROJECT));
}

#[test]
fn it_gives_the_open_workspace_a_label_and_says_why_it_could_not() {
    let label = "workspace:workspace:label:Urgent";
    let mut app = App::open(WIDE);
    app.tell_able(agents());
    app.follow_labels(&[WorkspaceLabelDefinition {
        name: "Urgent".into(),
        color: WorkspaceLabelColor::Red,
    }]);
    app.look_for("urgent");
    assert!(!app.is_there(&entry(label)), "no workspace is open");
    app.driver.press("escape");
    app.driver.click(&row("two"));
    app.asked.take();
    with(&mut app.driver, "k");
    app.settle();
    assert!(!app.is_there(&entry(label)), "one has to look for it");
    app.driver.type_text("tag");
    app.settle();
    app.take_entry(label);
    assert_eq!(app.asked.take(), ["label two: Urgent Red"]);
    assert_eq!(app.told_toast(), "");

    app.asked.is_broken.set(true);
    app.look_for("urgent");
    app.take_entry(label);
    assert!(app.told_toast().contains("It took too long"));
}

#[test]
fn it_archives_a_workspace_only_if_that_has_no_git() {
    let archive = "workspace:workspace:archive";
    let mut app = App::open(WIDE);
    app.asked.losses.replace(Some(vec![]));
    app.tell_able(agents());
    app.driver.click(&row("one"));
    app.look_for("archive workspace");
    assert!(!app.is_there(&entry(archive)));
    app.driver.press("escape");

    app.tell_all_of(directory_in("/plain", agents(), &["one", "two"]));
    app.asked.take();
    app.look_for("archive workspace");
    app.take_entry(archive);
    assert_eq!(app.asked.take()[..2], ["inspect one", "archive one"]);
}

#[test]
fn a_theme_is_chosen_in_it_and_with_the_key() {
    let mut app = App::open(WIDE);
    app.tell(agents());
    app.look_for("theme");
    assert!(!app.is_there(&entry("root:change-theme")));
    app.driver.press("escape");

    let now = app.with_themes(ThemeChoice::Light);
    app.look_for("change theme");
    app.driver.click(&entry("root:change-theme"));
    app.settle();
    app.take_entry("root:themes:built-in:pureBlack");
    assert_eq!(now.get(), ThemeChoice::PureBlack);

    let key = match Keyboard::NATIVE {
        Keyboard::Mac => "cmd-shift-t",
        Keyboard::Other => "ctrl-alt-t",
    };
    app.driver.press(key);
    assert_eq!(now.get(), ThemeChoice::Light, "it starts again");
    open_settings(&mut app);
    app.driver.press(key);
    assert_eq!(now.get(), ThemeChoice::Dark);
}

#[test]
fn a_file_that_is_chosen_opens_in_a_tab_and_gives_its_path() {
    let copy_path = "workspace:tab:copy-file-path";
    let mut app = App::with_archive();
    app.driver.click(&row("one"));
    app.look_for("copy file path");
    assert!(!app.is_there(&entry(copy_path)), "no file is open");
    app.driver.press("escape");

    with(&mut app.driver, "p");
    app.settle();
    let file = Name::of("command-center-file-row", "src/main.rs");
    app.asked.take();
    app.driver.click(&file);
    app.settle();
    assert!(!app.is_open());
    let tab = list::tab(&Subject::File("src/main.rs".into()));
    assert!(app.is_there(&tab));
    let told = app.asked.take();
    assert!(told.contains(&"open src/main.rs in /".into()), "{told:?}");

    app.look_for("copy file path");
    app.take_entry(copy_path);
    let copied = app.driver.update(|_, cx| cx.read_from_clipboard()?.text());
    assert_eq!(copied.as_deref(), Some("/src/main.rs"));
}

/// It has a tab again, and stays in the archive.
#[test]
fn an_archived_agent_that_is_chosen_opens() {
    let mut app = App::with_archive();
    app.driver.click(&row("one"));
    app.settle();
    let tab = list::tab(&Subject::Agent("gone".into()));
    assert!(!app.is_there(&tab));
    with(&mut app.driver, "y");
    app.settle();
    assert!(app.is_there(&center::tab(Tab::Archived)));
    app.asked.take();
    app.driver
        .click(&Name::of("command-center-archived-agent", "gone"));
    app.settle();
    assert!(!app.is_open());
    assert!(app.is_there(&tab));
    let told = app.asked.take();
    assert!(told.iter().any(|told| told.contains("gone")), "{told:?}");
    assert!(!told.iter().any(|told| told.starts_with("bring back")));
}
