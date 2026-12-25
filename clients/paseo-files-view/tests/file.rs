//! Opens files as a person would, without a window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    ClipboardItem, Context, Entity, PlatformInput, ScrollDelta, ScrollEvent, Subscription, Window,
    point, px, size,
};
use paseo_files::{Content, DISCONNECTED, Link, Reader};
use paseo_files_view::{Bytes, FileEvent, FileState, FileView, Location, names};
use paseo_ui::content::Choices;
use paseo_ui::driver::Driver;
use paseo_ui::find_bar::Names;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;

struct App {
    file: Entity<FileView>,
    heard: Vec<FileEvent>,
    _subscription: Subscription,
}

impl Render for App {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.file.clone()
    }
}

struct Person {
    driver: Driver,
    app: Entity<App>,
}

fn found(content: Content, bytes: &[u8]) -> FileState {
    FileState::Found {
        content,
        size: bytes.len() as u64,
        bytes: Bytes::Read(bytes.into()),
    }
}

impl Person {
    fn opens(path: &str, reader: Reader) -> Self {
        let made = Rc::new(RefCell::new(None));
        let out = made.clone();
        let location = Location {
            path: path.into(),
            workspace: Some("/w".into()),
        };
        let choices = Choices {
            ui: "Liberation Sans".into(),
            mono: "Liberation Mono".into(),
            syntax: paseo_highlight::Theme::One,
        };
        let driver = Driver::open(size(px(1000.), px(700.)), Preference::Auto, |_, cx| {
            out.replace(Some(cx.entity()));
            let file = cx.new(|_| FileView::new(location, choices, reader));
            App {
                _subscription: cx.subscribe(&file, |app: &mut App, _, event: &FileEvent, _| {
                    app.heard.push(event.clone());
                }),
                file,
                heard: vec![],
            }
        });
        let app = made.take().expect("it was made");
        Self { driver, app }
    }

    fn reads(path: &str, text: &str) -> Self {
        let mut person = Self::opens(path, Reader::Computer);
        person.tell(found(Content::Text, text.as_bytes()));
        person
    }

    fn file<R>(&mut self, change: impl FnOnce(&mut FileView, &mut Context<FileView>) -> R) -> R {
        let app = self.app.clone();
        let made = self.driver.update(|_, cx| {
            let file = app.read(cx).file.clone();
            file.update(cx, change)
        });
        self.driver.wait(Duration::from_millis(200));
        made
    }

    fn tell(&mut self, state: FileState) {
        self.file(|file, cx| file.tell(state, cx));
    }

    fn heard(&mut self) -> Vec<FileEvent> {
        let app = self.app.clone();
        self.driver
            .update(|_, cx| app.update(cx, |app, _| std::mem::take(&mut app.heard)))
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn label(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(200));
    }

    fn scrolls(&mut self, name: &Name, down: f32) {
        let position = self.driver.find(name).expect("it is there").center();
        self.driver.move_mouse(position);
        let event = PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-down))),
            ..ScrollEvent::default()
        });
        self.driver.update(|window, cx| {
            window.dispatch_event(event, cx);
        });
        self.driver.wait(Duration::from_millis(20));
    }

    /// What the bar says about the matches.
    fn matches(&mut self) -> String {
        let heard = self.driver.heard(&Names::found(&names::FILE_FIND));
        heard.expect("the bar").value.unwrap_or_default()
    }

    fn copies(&mut self) -> Option<String> {
        self.driver
            .update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string(String::new())));
        self.driver.press("secondary-c");
        self.driver.update(|_, cx| cx.read_from_clipboard()?.text())
    }
}

#[test]
fn it_says_what_became_of_the_file() {
    let mut person = Person::opens("a.rs", Reader::Computer);
    assert!(person.sees(&names::FILE_LOADING));
    person.file(|file, cx| file.tell_link(Link::Offline, cx));
    let message = person.label(&names::FILE_MESSAGE);
    assert_eq!(message.as_deref(), Some(DISCONNECTED));
    assert!(!person.sees(&names::FILE_RETRY));

    person.file(|file, cx| file.tell_link(Link::Online, cx));
    person.tell(FileState::Missing);
    let message = person.label(&names::FILE_MESSAGE);
    assert_eq!(message.as_deref(), Some("File not found"));
    person.click(&names::FILE_RETRY);
    assert!(matches!(person.heard()[..], [FileEvent::Retry]));

    person.tell(FileState::Failed("No access".into()));
    let message = person.label(&names::FILE_MESSAGE);
    assert_eq!(message.as_deref(), Some("No access"));

    person.tell(found(Content::Text, b"one\ntwo"));
    let lines = person.label(&names::FILE_LINES);
    assert_eq!(lines.as_deref(), Some("2 lines"));
    assert!(!person.sees(&names::FILE_VIEWS));
    // What is there can still be read without the daemon.
    person.file(|file, cx| file.tell_link(Link::Offline, cx));
    assert!(person.sees(&names::EDITOR));
}

#[test]
fn a_file_without_a_view_can_be_downloaded() {
    let mut person = Person::opens("a.bin", Reader::Computer);
    assert!(!person.file(|file, _| file.needs_bytes(Content::Binary, 3)));
    person.tell(FileState::Found {
        content: Content::Binary,
        size: 3000,
        bytes: Bytes::Loading,
    });
    person.click(&names::FILE_DOWNLOAD);
    assert!(matches!(person.heard()[..], [FileEvent::Download]));
}

#[test]
fn a_large_text_is_not_even_read() {
    let large = 60 << 20;
    let mut person = Person::opens("a.txt", Reader::Computer);
    assert!(!person.file(|file, _| file.needs_bytes(Content::Text, large)));
    person.tell(FileState::Found {
        content: Content::Text,
        size: large,
        bytes: Bytes::Loading,
    });
    assert!(person.sees(&names::FILE_TOO_LARGE));
}

#[test]
fn a_page_scrolls_to_the_link_that_the_keyboard_is_on() {
    let text = "Some words\n\n".repeat(100) + "[far](b.md)\n\n" + &"More words\n\n".repeat(100);
    let mut person = Person::reads("a.md", &text);
    let link = Name::of("link", "0-0-0");
    for _ in 0..10 {
        person.driver.press("tab");
        person.driver.update(|window, cx| window.focus_next(cx));
        person.driver.wait(Duration::from_millis(20));
        if person.driver.has_focus(&link) {
            break;
        }
    }
    assert!(person.driver.has_focus(&link));
    let place = person.driver.find(&link).expect("it has the focus");
    assert!(
        place.top() > px(0.) && place.bottom() <= px(700.),
        "{place:?}"
    );
}

#[test]
fn a_page_can_be_seen_as_its_source() {
    let mut person = Person::reads("a.md", "---\nname: x\n---\n# One\n\n![p](p.png)\n");
    assert!(person.sees(&names::MARKDOWN) && person.sees(&names::FRONT_MATTER));
    assert!(!person.sees(&names::FILE_CURSOR));
    match &person.heard()[..] {
        [FileEvent::Wanted(source)] => assert_eq!(source, "p.png"),
        heard => panic!("{heard:?}"),
    }
    person.click(&names::FILE_SOURCE);
    assert!(person.sees(&names::EDITOR) && !person.sees(&names::MARKDOWN));
    let cursor = person.label(&names::FILE_CURSOR);
    assert_eq!(cursor.as_deref(), Some("Line 1, column 1"));

    // The page was not seen when this came.
    person.tell(found(Content::Text, b"# Two"));
    person.click(&names::FILE_PREVIEW);
    assert!(person.sees(&names::MARKDOWN) && !person.sees(&names::FRONT_MATTER));
}

#[test]
fn a_link_to_a_line_leads_into_the_source() {
    let text = "word\n".repeat(500);
    let mut person = Person::opens("a.md", Reader::Computer);
    person.file(|file, cx| file.show_line(300, cx));
    person.tell(found(Content::Text, text.as_bytes()));
    let cursor = person.label(&names::FILE_CURSOR);
    assert_eq!(cursor.as_deref(), Some("Line 300, column 1"));
    person.click(&names::FILE_PREVIEW);
    person.file(|file, cx| file.show_line(20, cx));
    let cursor = person.label(&names::FILE_CURSOR);
    assert_eq!(cursor.as_deref(), Some("Line 20, column 1"));
}

#[test]
fn a_text_can_be_selected_and_copied() {
    let mut person = Person::reads("a.rs", "let one = 1;\nlet two = 2;");
    person.click(&names::EDITOR);
    person.driver.press("secondary-a");
    assert_eq!(
        person.copies().as_deref(),
        Some("let one = 1;\nlet two = 2;")
    );
}

#[test]
fn a_picture_fills_the_pane() {
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"/>"#;
    let mut person = Person::opens("a.svg", Reader::Computer);
    person.tell(found(Content::Image, svg));
    let pane = person.driver.find(&names::FILE).expect("the pane");
    assert_eq!(person.driver.find(&names::PICTURE), Some(pane));
    person.tell(found(Content::Image, b"no picture"));
    assert!(!person.sees(&names::PICTURE) && !person.sees(&names::FILE_LOADING));
}

#[test]
fn a_phone_shows_larger_files_with_numbers_and_without_a_cursor() {
    let mut person = Person::opens("a.rs", Reader::Phone);
    person.tell(found(Content::Text, b"let one = 1;"));
    assert!(person.sees(&names::EDITOR) && !person.sees(&names::FILE_CURSOR));
}

/// Only files of up to one megabyte can be changed.
#[test]
fn a_text_that_nobody_can_change_is_searched_too() {
    let text = format!(
        "\nneedle first\n{}needle last\n",
        "plain source line\n".repeat(70_000)
    );
    let mut person = Person::reads("large.txt", &text);
    let field = Names::field(&names::FILE_FIND);
    let editor = person.driver.find(&names::EDITOR).expect("the text");
    person
        .driver
        .click_at(editor.origin + point(px(80.), px(12.)));
    // The main key, as each system has it.
    let main = |key: &str| match cfg!(target_os = "macos") {
        true => format!("cmd-{key}"),
        false => format!("ctrl-{key}"),
    };
    person.driver.press(&main("f"));
    assert!(person.driver.has_focus(&field));
    person.driver.type_text("needle");
    assert_eq!(person.matches(), "1 of 2");
    assert!(!person.sees(&Names::more(&names::FILE_FIND)));
    person.driver.press("enter");
    assert_eq!(person.matches(), "2 of 2");

    person.driver.press("escape");
    assert!(!person.sees(&names::FILE_FIND));
    assert!(person.driver.has_focus(&names::EDITOR));
    assert_eq!(person.copies().as_deref(), Some("needle"));
    person.driver.press(&main("f"));
    let found = person.driver.heard(&field).expect("the field").value;
    assert_eq!(found.as_deref(), Some("needle"));
    person.driver.press(&main("a"));
    person.driver.type_text("plain");
    assert_eq!(person.matches(), "1 of 10000+");

    // The other keys that look for something work there as well.
    person.click(&names::EDITOR);
    person.driver.press("f3");
    assert_eq!(person.matches(), "18 of 10000+");
    person.driver.press("f3");
    assert_eq!(person.matches(), "19 of 10000+");
    person.driver.press("escape");
    assert!(!person.sees(&names::FILE_FIND));
    person.driver.press(&main("alt-g"));
    assert!(person.driver.has_focus(&names::file_line_field(0)));
}

#[test]
fn a_huge_text_is_shown_without_colors() {
    let mut person = Person::reads("plain.txt", &"plain source\n".repeat(1_050_000));
    let lines = person.label(&names::FILE_LINES);
    assert_eq!(lines.as_deref(), Some("1050001 lines"));
    person.click(&names::EDITOR);
    person.driver.press("end");
    assert!(person.sees(&names::EDITOR));
}

#[test]
fn both_views_stay_where_they_were_scrolled_to() {
    let text = "word\n\n".repeat(400);
    let mut person = Person::reads("long.md", &text);
    let top = |person: &mut Person| person.driver.find(&names::MARKDOWN).expect("it").top();
    person.scrolls(&names::MARKDOWN_SCROLL, 700.);
    let page = top(&mut person);
    assert!(page < px(-500.), "{page:?}");
    person.click(&names::FILE_SOURCE);
    person.scrolls(&names::EDITOR, 900.);
    // The line under the same place tells how far it is scrolled.
    person.click(&names::EDITOR);
    let before = person.label(&names::FILE_CURSOR).expect("the cursor");
    let line = before.trim_start_matches("Line ").split(',').next();
    assert!(line.unwrap().parse::<u32>().unwrap() > 45, "{before}");
    person.click(&names::FILE_PREVIEW);
    assert_eq!(top(&mut person), page);
    person.click(&names::FILE_SOURCE);
    person.click(&names::EDITOR);
    assert_eq!(person.label(&names::FILE_CURSOR), Some(before));
}

#[test]
fn a_line_can_be_gone_to_again() {
    let text = "word\n".repeat(500);
    let mut person = Person::reads("a.ts", &text);
    for line in [46, 403, 46, 46] {
        person.file(|file, cx| file.show_line(line, cx));
        let cursor = person.label(&names::FILE_CURSOR);
        assert_eq!(cursor, Some(format!("Line {line}, column 1")));
        person.click(&names::EDITOR);
        person.driver.press("ctrl-home");
    }
}

#[test]
fn a_page_of_a_browser_opens_at_a_line_as_its_source() {
    let mut person = Person::opens("plan.html", Reader::Computer);
    person.file(|file, cx| file.show_line(2, cx));
    person.tell(found(Content::Text, b"<!doctype html>\n<h1>One</h1>\n"));
    assert!(person.sees(&names::EDITOR) && !person.sees(&names::HTML));
    let cursor = person.label(&names::FILE_CURSOR);
    assert_eq!(cursor.as_deref(), Some("Line 2, column 1"));
}

#[test]
fn a_picture_that_changes_on_the_disk_is_shown_anew() {
    let svg = |width: u32| {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="10"/>"#)
    };
    let mut person = Person::opens("a.svg", Reader::Computer);
    person.tell(found(Content::Image, svg(20).as_bytes()));
    assert!(person.sees(&names::PICTURE));
    person.tell(found(Content::Image, svg(200).as_bytes()));
    assert!(person.sees(&names::PICTURE) && !person.sees(&names::FILE_LOADING));
}

#[test]
fn the_pictures_of_a_page_are_asked_for_as_they_are_written() {
    let text = "![a](./a.png)\n\n![b](../data/b.png?v=2#preview)\n";
    let mut person = Person::reads("docs/guide.md", text);
    let heard = person.heard();
    let wanted: Vec<_> = heard
        .iter()
        .map(|event| match event {
            FileEvent::Wanted(source) => source.as_str(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(wanted, ["./a.png", "../data/b.png?v=2#preview"]);
}
