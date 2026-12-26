//! Uses the panel as a person would, without a window and without a daemon.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Entity, Pixels, Size, px, size};
use paseo_changes::{Checkout, Comparison, Diff, Git, Problem};
use paseo_changes_view::{
    Layout, Panel, PanelEvent, Preferences, Shows, Status, Told,
    names::{self, folder, header},
};
use paseo_content::diff::{Arrangement, Body, Change, File, Hunk, Line, Span};
use paseo_protocol::DiffErrorCode;
use paseo_ui::content::Choices;
use paseo_ui::driver::Driver;
use paseo_ui::file_menu::{FileAction, Offers};
use paseo_ui::names::{Name, diff_header};
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::Preference;
use paseo_ui::tree::pressed;

const WINDOW: Size<Pixels> = size(px(1000.), px(700.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

struct Person {
    driver: Driver,
    panel: Entity<Panel>,
    heard: Rc<RefCell<Vec<PanelEvent>>>,
}

fn changed(path: &str, change: Change) -> Arc<File> {
    let line = |kind, text: &str| Line {
        kind,
        text: text.into(),
        pieces: vec![],
    };
    use paseo_content::changes::Kind::{Added, Removed};
    let one = Span { start: 1, count: 1 };
    Arc::new(File {
        path: path.into(),
        old_path: None,
        change,
        additions: 1,
        deletions: 1,
        body: Body::Hunks(vec![Hunk {
            old: one,
            new: one,
            lines: vec![line(Removed, "before"), line(Added, "after")],
        }]),
    })
}

/// In the order of the tree, as the daemon's changes are kept.
fn files() -> Vec<Arc<File>> {
    vec![
        changed("src/deep/a.rs", Change::Modified),
        changed("src/b.rs", Change::Deleted),
        Arc::new(File {
            old_path: Some("before.md".into()),
            ..(*changed("readme.md", Change::Modified)).clone()
        }),
    ]
}

fn git() -> Git {
    Git {
        branch: Some("feature".into()),
        base: Some("main".into()),
        is_dirty: true,
        ahead: 1,
        ..Git::default()
    }
}

fn told(files: Vec<Arc<File>>) -> Told {
    Told {
        status: Status::Known(Checkout {
            git: Some(git()),
            error: None,
        }),
        diff: Diff::Files {
            files,
            is_too_large: false,
        },
        refreshes: Some(false),
        ..Told::default()
    }
}

impl Person {
    /// Before the daemon told anything.
    fn waiting(window: Size<Pixels>, shows: Shows) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events) = (made.clone(), heard.clone());
        let driver = Driver::open(window, Preference::Auto, move |window, cx| {
            let look = Choices {
                ui: "Sans".into(),
                mono: "Mono".into(),
                syntax: paseo_highlight::Theme::One,
            };
            let offers = Offers {
                actions: vec![
                    FileAction::Open,
                    FileAction::CopyPath,
                    FileAction::Duplicate,
                    FileAction::Discard,
                ],
                ..Offers::default()
            };
            let me = cx.entity();
            let hear = move |_: &mut Panel, _, event: &PanelEvent, _: &mut Context<Panel>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&me, hear).detach();
            out.replace(Some(me));
            Panel::new(shows, look, offers, window, cx)
        });
        let panel = made.take().expect("it was made");
        Self {
            driver,
            panel,
            heard,
        }
    }

    fn reads(shows: Shows) -> Self {
        let mut person = Self::waiting(WINDOW, shows);
        person.told(told(files()));
        person
    }

    fn change<R>(&mut self, change: impl FnOnce(&mut Panel, &mut Context<Panel>) -> R) -> R {
        let panel = self.panel.clone();
        let made = self.driver.update(|_, cx| panel.update(cx, change));
        self.driver.wait(Duration::from_millis(20));
        made
    }

    fn told(&mut self, told: Told) {
        self.change(|panel, cx| panel.tell(told, cx));
    }

    fn heard(&self) -> Vec<PanelEvent> {
        self.heard.take()
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    /// Opens the menu, waits until it is there, and chooses from it.
    fn choose(&mut self, menu: &Name, item: &Name) {
        self.driver.click(menu);
        self.driver.wait(Duration::from_millis(400));
        self.driver.click(item);
        self.driver.wait(Duration::from_millis(400));
    }
}

fn preferred(change: impl FnOnce(&mut Preferences)) -> PanelEvent {
    let mut preferences = Preferences::default();
    change(&mut preferences);
    PanelEvent::Preferred(preferences)
}

#[test]
fn a_file_in_the_sidebar_opens_the_changes() {
    let mut person = Person::reads(Shows::Tree);
    person.driver.click(&pressed(&names::file(0)));
    let path = Some("src/deep/a.rs".to_owned());
    assert_eq!(person.heard(), [PanelEvent::OpenChanges(path)]);
    person.choose(&names::OPTIONS, &names::OPEN_TAB);
    assert_eq!(person.heard(), [PanelEvent::OpenChanges(None)]);
    assert!(!person.sees(&names::COLLAPSE_ALL));
}

#[test]
fn a_folder_opens_and_closes() {
    let mut person = Person::reads(Shows::Tree);
    person.driver.click(&pressed(&folder("src")));
    assert!(!person.sees(&pressed(&names::file(0))));
    assert!(person.sees(&pressed(&names::file(2))));
    let closed = Layout {
        folders: HashSet::from(["src".to_owned()]),
        ..Layout::default()
    };
    assert_eq!(person.heard(), [PanelEvent::Arranged(closed)]);
    person.driver.click(&pressed(&folder("src")));
    assert!(person.sees(&pressed(&names::file(0))));
    assert_eq!(person.heard(), [PanelEvent::Arranged(Layout::default())]);
}

#[test]
fn collapsing_a_folder_also_closes_what_is_in_it() {
    let mut person = Person::reads(Shows::Tree);
    person.driver.right_click(&pressed(&folder("src")));
    person.driver.wait(Duration::from_millis(400));
    let menu = Name::of(folder("src").as_str(), "collapse-folder");
    person.driver.click(&menu);
    let [PanelEvent::Arranged(layout)] = &person.heard()[..] else {
        panic!("it was closed once");
    };
    let folders = ["src", "src/deep"].map(str::to_owned);
    assert_eq!(layout.folders, HashSet::from(folders));
}

#[test]
fn the_menu_of_a_file_tells_what_somebody_wants() {
    let mut person = Person::reads(Shows::Tree);
    let part = |index, name| Name::of(names::file(index).as_str(), name);
    person.change(|panel, cx| panel.set_comparison(Comparison::Uncommitted, cx));
    person.driver.right_click(&pressed(&names::file(2)));
    person.driver.wait(Duration::from_millis(400));
    assert!(!person.sees(&part(2, "collapse-folder")));
    person.driver.click(&part(2, "revert"));
    let wanted = PanelEvent::File {
        action: FileAction::Discard,
        path: "readme.md".into(),
        old_path: Some("before.md".into()),
    };
    assert_eq!(person.heard(), [wanted]);
    person.driver.wait(Duration::from_millis(400));
    // This one was deleted, so there is nothing to open.
    person.driver.right_click(&pressed(&names::file(1)));
    person.driver.wait(Duration::from_millis(400));
    assert!(person.sees(&part(1, "copy-path")));
    assert!(!person.sees(&part(1, "open")));
    assert!(!person.sees(&part(1, "duplicate")));
}

#[test]
fn a_header_has_the_menu_of_its_file() {
    let mut person = Person::reads(Shows::Changes);
    person.driver.right_click(&diff_header(0));
    person.driver.wait(Duration::from_millis(400));
    person
        .driver
        .click(&Name::of(header(0).as_str(), "copy-path"));
    let wanted = PanelEvent::File {
        action: FileAction::CopyPath,
        path: "src/deep/a.rs".into(),
        old_path: None,
    };
    assert_eq!(person.heard(), [wanted]);
}

#[test]
fn a_finger_that_rests_opens_the_same_menus() {
    let mut person = Person::reads(Shows::Tree);
    let part = |row: &Name| Name::of(row.as_str(), "copy-path");
    person.driver.rest(&pressed(&names::file(2)));
    person.driver.wait(Duration::from_millis(400));
    assert!(person.sees(&part(&names::file(2))));
    let mut person = Person::reads(Shows::Changes);
    person.driver.rest(&diff_header(0));
    person.driver.wait(Duration::from_millis(400));
    assert!(person.sees(&part(&header(0))));
    assert_eq!(person.heard(), []);
}

#[test]
fn another_comparison_is_chosen_from_the_menu() {
    let mut person = Person::reads(Shows::Both);
    person.choose(&names::MODE, &names::MODE_COMMITTED);
    assert_eq!(person.heard(), [PanelEvent::Compared(Comparison::Base)]);
    // The tab leaves that to the sidebar.
    assert!(!Person::reads(Shows::Changes).sees(&names::MODE));
}

#[test]
fn the_options_are_told_to_be_kept() {
    let mut person = Person::reads(Shows::Both);
    person.choose(&names::OPTIONS, &names::SPACES);
    assert_eq!(person.heard(), [preferred(|it| it.ignores_spaces = true)]);
    person.change(|panel, cx| panel.set_preferences(Preferences::default(), cx));
    person.choose(&names::OPTIONS, &names::INLINE);
    assert_eq!(person.heard(), [preferred(|it| it.is_inline = true)]);
    // The tab has buttons for most of them.
    let mut person = Person::reads(Shows::Changes);
    person.driver.click(&names::WRAP);
    person.driver.click(&names::LAYOUT);
    let split = |it: &mut Preferences| {
        it.wraps = true;
        it.arrangement = Arrangement::Split;
    };
    let wraps = preferred(|it| it.wraps = true);
    assert_eq!(person.heard(), [wraps, preferred(split)]);
}

#[test]
fn all_files_close_and_open_together() {
    let mut person = Person::reads(Shows::Changes);
    person.driver.click(&names::COLLAPSE_ALL);
    let layout = Layout {
        files: files().iter().map(|file| file.path.clone()).collect(),
        ..Layout::default()
    };
    assert_eq!(person.heard(), [PanelEvent::Arranged(layout)]);
    person.driver.click(&names::COLLAPSE_ALL);
    assert_eq!(person.heard(), [PanelEvent::Arranged(Layout::default())]);
    // One by one it comes to the same.
    person.driver.click(&diff_header(0));
    let layout = Layout {
        files: HashSet::from(["src/deep/a.rs".to_owned()]),
        ..Layout::default()
    };
    assert_eq!(person.heard(), [PanelEvent::Arranged(layout)]);
}

#[test]
fn the_tree_is_beside_the_changes_if_somebody_wants_it() {
    let mut person = Person::reads(Shows::Both);
    assert!(!person.sees(&names::TREE));
    person.driver.click(&names::TOGGLE_TREE);
    assert!(person.sees(&names::TREE));
    let layout = Layout {
        shows_tree: true,
        ..Layout::default()
    };
    assert_eq!(person.heard(), [PanelEvent::Arranged(layout)]);
    // A file goes to its changes, and opens them.
    person.driver.click(&diff_header(2));
    person.heard();
    person.driver.click(&pressed(&names::file(2)));
    let [PanelEvent::Arranged(layout)] = &person.heard()[..] else {
        panic!("only the file was opened");
    };
    assert_eq!(layout.files, HashSet::new());
    // The edge moves, and that is kept as well. The first points only tell that it is dragged.
    let edge = Name::of(names::RAIL.as_str(), "resize-handle");
    person.driver.drag(&edge, -40);
    let Some(PanelEvent::Arranged(layout)) = person.heard().pop() else {
        panic!("the width was not told");
    };
    assert_eq!(layout.tree_width, px(253.));
}

#[test]
fn a_phone_has_no_second_side() {
    let mut person = Person::waiting(PHONE, Shows::Both);
    person.told(told(files()));
    person.change(|panel, cx| {
        let layout = Layout {
            shows_tree: true,
            ..Layout::default()
        };
        panel.set_layout(layout, cx);
    });
    assert!(person.sees(&names::TOOLBAR));
    assert!(!person.sees(&names::TREE));
    assert!(!person.sees(&names::TOGGLE_TREE));
}

#[test]
fn it_says_why_there_are_no_changes() {
    let mut person = Person::waiting(WINDOW, Shows::Both);
    assert!(person.sees(&names::LOADING));
    assert!(!person.sees(&names::TOOLBAR));

    let mut now = told(vec![]);
    now.status = Status::Known(Checkout::default());
    person.told(now.clone());
    assert!(person.sees(&names::NOT_GIT));
    assert!(!person.sees(&names::TOOLBAR));

    now = told(vec![]);
    now.diff = Diff::Loading(vec![]);
    person.told(now.clone());
    assert!(person.sees(&names::LOADING));
    assert!(!person.sees(&names::COUNTS));

    now.diff = Diff::Files {
        files: vec![],
        is_too_large: true,
    };
    person.told(now);
    assert!(person.sees(&names::TOO_LARGE));
}

#[test]
fn an_empty_comparison_leads_to_the_other_one() {
    let mut person = Person::waiting(WINDOW, Shows::Both);
    person.told(told(vec![]));
    assert!(person.sees(&names::MESSAGE));
    person.change(|panel, cx| panel.set_comparison(Comparison::Uncommitted, cx));
    person.driver.click(&names::SWITCH);
    assert_eq!(person.heard(), [PanelEvent::Compared(Comparison::Base)]);
    person.driver.click(&names::SWITCH);
    let back = PanelEvent::Compared(Comparison::Uncommitted);
    assert_eq!(person.heard(), [back]);
    // It may only look as if nothing changed.
    let hides = Preferences {
        ignores_spaces: true,
        ..Preferences::default()
    };
    person.change(|panel, cx| panel.set_preferences(hides, cx));
    assert!(!person.sees(&names::SWITCH));
}

#[test]
fn it_reads_again_only_where_the_daemon_can() {
    let mut person = Person::reads(Shows::Both);
    person.driver.click(&names::REFRESH);
    assert_eq!(person.heard(), [PanelEvent::Refresh]);
    let mut now = told(files());
    now.refreshes = Some(true);
    person.told(now.clone());
    person.driver.click(&names::REFRESH);
    assert_eq!(person.heard(), []);
    now.refreshes = None;
    person.told(now);
    assert!(!person.sees(&names::REFRESH));
}

/// Only here nothing else is shown than what would be lost.
#[test]
fn only_what_is_not_committed_can_be_taken_back() {
    let folder = folder("src");
    let menus = |shows: Shows, row: Name, name: &Name| {
        let mut person = Person::reads(shows);
        let mut offers = |comparison| {
            person.change(|panel, cx| panel.set_comparison(comparison, cx));
            person.driver.right_click(&row);
            person.driver.wait(Duration::from_millis(400));
            let part = |part| Name::of(name.as_str(), part);
            assert!(person.sees(&part("copy-path")));
            let discards = person.sees(&part("revert"));
            person.driver.press("escape");
            person.driver.wait(Duration::from_millis(400));
            discards
        };
        [Comparison::All, Comparison::Uncommitted, Comparison::Base].map(&mut offers)
    };
    let expected = [false, true, false];
    assert_eq!(menus(Shows::Tree, pressed(&folder), &folder), expected);
    let file = names::file(0);
    assert_eq!(menus(Shows::Tree, pressed(&file), &file), expected);
    assert_eq!(menus(Shows::Changes, diff_header(0), &header(0)), expected);
}

#[test]
fn what_can_be_done_changes_with_the_daemon() {
    let mut person = Person::reads(Shows::Tree);
    let offers = Offers {
        actions: vec![FileAction::Download],
        ..Offers::default()
    };
    person.change(|panel, cx| panel.set_offers(offers, cx));
    person.driver.right_click(&pressed(&names::file(0)));
    person.driver.wait(Duration::from_millis(400));
    let part = |part| Name::of(names::file(0).as_str(), part);
    assert!(person.sees(&part("download")) && !person.sees(&part("copy-path")));
}

#[test]
fn the_tree_is_there_before_the_changes() {
    let mut now = told(vec![]);
    now.diff = Diff::Loading(files());
    let mut tree = Person::waiting(WINDOW, Shows::Tree);
    tree.told(now.clone());
    assert!(tree.sees(&pressed(&names::file(0))) && !tree.sees(&names::LOADING));
    let mut changes = Person::waiting(WINDOW, Shows::Changes);
    changes.told(now);
    assert!(changes.sees(&names::LOADING) && !changes.sees(&diff_header(0)));
    changes.told(told(files()));
    assert!(!changes.sees(&names::LOADING) && changes.sees(&diff_header(0)));
}

#[test]
fn what_went_wrong_is_said() {
    let mut person = Person::waiting(WINDOW, Shows::Both);
    let mut now = told(vec![]);
    person.told(now.clone());
    let said = |person: &mut Person| person.driver.heard(&names::MESSAGE)?.label;
    assert_eq!(said(&mut person).as_deref(), Some("No changes to display"));
    let message = "Comparison base is unavailable.";
    now.diff = Diff::Failed(Problem {
        code: DiffErrorCode::INVALIDCOMPARE,
        message: message.into(),
    });
    person.told(now);
    assert_eq!(said(&mut person).as_deref(), Some(message));
}

#[test]
fn a_button_says_what_it_does_next() {
    let mut person = Person::reads(Shows::Changes);
    for (name, first, second) in [
        (
            names::COLLAPSE_ALL,
            "Collapse all files",
            "Expand all files",
        ),
        (
            names::LAYOUT,
            "Switch to side-by-side diff",
            "Switch to unified diff",
        ),
        (names::SPACES, "Hide whitespace", "Show whitespace"),
        (names::WRAP, "Wrap long lines", "Scroll long lines"),
    ] {
        for label in [first, second] {
            let heard = person.driver.heard(&name).expect("a button");
            assert_eq!(heard.label.as_deref(), Some(label));
            person.driver.click(&name);
        }
    }
    // What changes all of the workspace is in the sidebar.
    for name in [names::OPTIONS, names::REPOSITORY, names::COUNTS] {
        assert!(!person.sees(&name));
    }
}

#[test]
fn a_phone_has_larger_buttons_and_no_empty_tree() {
    let mut person = Person::waiting(PHONE, Shows::Both);
    person.driver.update(|_, cx| cx.set_global(Pointer::Finger));
    person.told(told(files()));
    let options = person.driver.find(&names::OPTIONS).expect("a button");
    assert_eq!(options.size, size(px(44.), px(44.)));
    assert!(person.sees(&names::JUMP));
    person.told(told(vec![]));
    assert!(!person.sees(&names::JUMP));
}

#[test]
fn the_text_of_a_line_is_copied_from_the_menu() {
    let mut person = Person::reads(Shows::Changes);
    person.driver.press("escape");
    let header = person.driver.find(&diff_header(0)).expect("a header");
    let line = header.bottom_left() + gpui::point(px(100.), px(18. * 1.5));
    let copies = |person: &mut Person, item: &Name| {
        person.driver.update(|_, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".into()));
        });
        person.driver.update(|window, cx| {
            use gpui::InputEvent;
            let event = gpui::MouseDownEvent {
                button: gpui::MouseButton::Right,
                position: line,
                click_count: 1,
                ..gpui::MouseDownEvent::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        person.driver.wait(Duration::from_millis(400));
        person.driver.click(item);
        person.driver.press("escape");
        person.driver.wait(Duration::from_millis(400));
        let read = |cx: &mut gpui::App| cx.read_from_clipboard().and_then(|item| item.text());
        person.driver.update(|_, cx| read(cx))
    };
    assert_eq!(
        copies(&mut person, &names::COPY_LINE).as_deref(),
        Some("after")
    );
    // Nothing is selected.
    assert_eq!(copies(&mut person, &names::COPY).as_deref(), Some("before"));
    person.driver.click_at(line);
    person.driver.press("ctrl-a");
    // Another height does not end it.
    person.driver.resize(size(px(1000.), px(760.)));
    person.driver.wait(Duration::from_millis(200));
    let all = copies(&mut person, &names::COPY).expect("everything");
    assert!(all.contains("before\nafter"), "{all}");
}
