//! Opens files as a person would, without a window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{ClipboardItem, Context, Entity, Subscription, Window, px, size};
use paseo_files::{Content, DISCONNECTED, Link, Reader};
use paseo_files_view::{Bytes, FileEvent, FileState, FileView, Location, names};
use paseo_ui::content::Choices;
use paseo_ui::driver::Driver;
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
