//! Writes in files as a person would, without a window, on a disk that is far away.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, ClipboardItem, Context, Entity, Modifiers, Task, Window, point, px, size};
use paseo_files::draft::{Contents, News, NotRead, NotWritten, Over, Version, Write};
use paseo_files::{Content, Reader};
use paseo_files_view::{Bytes, Disk, FileState, FileView, Location, names};
use paseo_ui::content::Choices;
use paseo_ui::driver::Driver;
use paseo_ui::find_bar::Names;
use paseo_ui::names::Name;
use paseo_ui::question;
use paseo_ui::shell::{FocusNext, FocusPrevious};
use paseo_ui::theme::Preference;

const PATH: &str = "a.rs";

struct Far {
    file: Option<Vec<u8>>,
    version: u32,
    /// How long a question and its answer take together.
    takes: Duration,
    is_broken: bool,
    /// How often it was asked to write.
    writes: usize,
}

struct FarDisk(Rc<RefCell<Far>>);

impl Far {
    fn version(&self) -> Version {
        Version {
            modified_at: self.version.to_string(),
            revision: None,
        }
    }

    fn put(&mut self, text: &str) {
        self.file = Some(text.as_bytes().to_vec());
        self.version += 1;
    }

    fn text(&self) -> &str {
        str::from_utf8(self.file.as_deref().expect("a file")).unwrap()
    }
}

/// Does something halfway between a question and its answer.
fn far<T: 'static>(
    far: &Rc<RefCell<Far>>,
    cx: &App,
    work: impl FnOnce(&mut Far) -> T + 'static,
) -> Task<T> {
    let (far, half) = (far.clone(), far.borrow().takes / 2);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(half).await;
        let result = work(&mut far.borrow_mut());
        cx.background_executor().timer(half).await;
        result
    })
}

impl Disk for FarDisk {
    fn read(&self, cx: &mut App) -> Task<Result<Contents, NotRead>> {
        far(&self.0, cx, |far| {
            if far.is_broken {
                return Err(NotRead::Failed("No connection".into()));
            }
            Ok(Contents {
                bytes: far.file.clone().ok_or(NotRead::Missing)?.into(),
                version: far.version(),
            })
        })
    }

    fn write(&self, write: Write, cx: &mut App) -> Task<Result<Version, NotWritten>> {
        self.0.borrow_mut().writes += 1;
        far(&self.0, cx, move |far| {
            if far.is_broken {
                return Err(NotWritten::Failed("No connection".into()));
            }
            if far.file.is_none() {
                return Err(NotWritten::Deleted);
            }
            if let Over::Version(version) = &write.over
                && *version != far.version()
            {
                return Err(NotWritten::Changed);
            }
            far.put(&write.text);
            Ok(far.version())
        })
    }
}

struct Tab {
    file: Option<Entity<FileView>>,
}

impl Render for Tab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // As the window of the app does.
        gpui::div()
            .size_full()
            .on_action(|_: &FocusNext, window, cx| window.focus_next(cx))
            .on_action(|_: &FocusPrevious, window, cx| window.focus_prev(cx))
            .child(gpui::div().id("before").tab_index(0).size(px(1.)))
            .children(self.file.clone())
    }
}

struct Person {
    driver: Driver,
    tab: Entity<Tab>,
    far: Rc<RefCell<Far>>,
}

const MOMENT: Duration = Duration::from_millis(20);
const PAUSE: Duration = Duration::from_millis(900);

impl Person {
    fn opens(path: &str, text: &str) -> Self {
        let far = Rc::new(RefCell::new(Far {
            file: Some(text.as_bytes().to_vec()),
            version: 1,
            takes: Duration::ZERO,
            is_broken: false,
            writes: 0,
        }));
        let made = Rc::new(RefCell::new(None));
        let (out, disk) = (made.clone(), Rc::new(FarDisk(far.clone())));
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
            let file = cx.new(|cx| {
                let mut file =
                    FileView::new(location, choices, Reader::Computer).editable(disk, cx);
                assert!(!file.needs_bytes(Content::Text, 10));
                let found = FileState::Found {
                    content: Content::Text,
                    size: 10,
                    bytes: Bytes::Loading,
                };
                file.tell(found, cx);
                file
            });
            Tab { file: Some(file) }
        });
        let tab = made.take().expect("it was made");
        let mut person = Self { driver, tab, far };
        person.driver.wait(MOMENT);
        person
    }

    /// Clicks into the text and goes to its end.
    fn writes(text: &str) -> Self {
        let mut person = Self::opens(PATH, text);
        person.click(&names::EDITOR);
        person.presses("ctrl-end");
        person
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(MOMENT);
    }

    /// The keys as Linux has them. A Mac has Command in the place of Control, except to go sideways,
    /// where Option goes by words and Control by the parts of the code.
    fn presses(&mut self, keys: &str) {
        let on_mac = |key: &str| match key {
            "ctrl-m" => "alt-shift-m".to_owned(),
            "alt-u" => "cmd-shift-u".to_owned(),
            _ if key.ends_with("left") || key.ends_with("right") => match key.split_once('-') {
                Some(("ctrl", rest)) => format!("alt-{rest}"),
                Some(("alt", rest)) => format!("ctrl-{rest}"),
                _ => key.to_owned(),
            },
            _ => key.replace("ctrl-", "cmd-"),
        };
        let keys = match cfg!(target_os = "macos") {
            true => keys.split(' ').map(on_mac).collect::<Vec<_>>().join(" "),
            false => keys.to_owned(),
        };
        self.driver.press(&keys);
        self.driver.wait(MOMENT);
    }

    fn types(&mut self, text: &str) {
        self.driver.type_text(text);
        self.driver.wait(MOMENT);
    }

    fn file<R>(&mut self, change: impl FnOnce(&mut FileView, &mut Context<FileView>) -> R) -> R {
        let tab = self.tab.clone();
        let made = self.driver.update(|_, cx| {
            let file = tab.read(cx).file.clone().expect("it is open");
            file.update(cx, change)
        });
        self.driver.wait(MOMENT);
        made
    }

    fn closes(&mut self) {
        let tab = self.tab.clone();
        self.driver.update(|_, cx| {
            tab.update(cx, |tab, cx| {
                tab.file = None;
                cx.notify();
            });
        });
        self.driver.wait(MOMENT);
    }

    /// Somebody else writes it, and the daemon tells.
    fn others(&mut self, text: Option<&str>) {
        let news = {
            let mut far = self.far.borrow_mut();
            match text {
                Some(text) => {
                    far.put(text);
                    News::Changed(far.version())
                }
                None => {
                    far.file = None;
                    News::Deleted
                }
            }
        };
        self.file(|file, cx| file.tell_news(news, cx));
    }

    fn disk(&self) -> String {
        self.far.borrow().text().to_owned()
    }

    /// The whole text in the editor.
    fn text(&mut self) -> String {
        self.driver.press("secondary-a secondary-c");
        let copied = |cx: &mut App| cx.read_from_clipboard()?.text();
        self.driver.update(|_, cx| copied(cx)).unwrap_or_default()
    }

    /// What is selected in the editor.
    fn selected(&mut self) -> String {
        self.driver.press("secondary-c");
        let copied = |cx: &mut App| cx.read_from_clipboard()?.text();
        self.driver.update(|_, cx| copied(cx)).unwrap_or_default()
    }

    fn label(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }

    fn cursor(&mut self) -> String {
        let label = self.label(&names::FILE_CURSOR).expect("the cursor");
        let numbers = label.replace("Line ", "").replace(" column ", "");
        numbers.replace(',', ":")
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }
}

#[test]
fn it_is_saved_after_a_pause() {
    let mut person = Person::writes("one\n");
    assert_eq!(person.cursor(), "2:1");
    person.types("two");
    assert_eq!(
        person.label(&names::FILE_STATUS).as_deref(),
        Some("Unsaved changes")
    );
    assert_eq!(person.disk(), "one\n");
    assert!(person.file(|file, _| file.is_modified()));
    person.driver.wait(PAUSE);
    assert_eq!(person.disk(), "one\ntwo");
    assert!(!person.sees(&names::FILE_STATUS));
    assert!(!person.file(|file, _| file.is_modified()));
    person.types("!");
    person.presses("secondary-s");
    assert_eq!(person.disk(), "one\ntwo!");
}

#[test]
fn closing_saves_what_was_just_typed() {
    let mut person = Person::writes("one ");
    person.types("two");
    person.closes();
    assert_eq!(person.disk(), "one two");
}

#[test]
fn closing_while_it_is_saved_saves_the_rest() {
    let mut person = Person::writes("");
    person.far.borrow_mut().takes = Duration::from_secs(4);
    person.types("one");
    person.presses("secondary-s");
    assert!(person.sees(&names::FILE_SAVING));
    person.types(" two");
    person.closes();
    person.driver.wait(Duration::from_secs(10));
    assert_eq!(person.disk(), "one two");
    assert_eq!(person.far.borrow().writes, 2);
}

#[test]
fn closing_does_not_write_over_others() {
    let mut person = Person::writes("");
    person.far.borrow_mut().takes = Duration::from_secs(4);
    person.types("one");
    person.presses("secondary-s");
    person.types(" two");
    person.far.borrow_mut().put("other");
    person.closes();
    person.driver.wait(Duration::from_secs(10));
    assert_eq!(person.disk(), "other");
}

#[test]
fn a_slow_connection_gets_everything_in_the_end() {
    let mut person = Person::writes("");
    person.far.borrow_mut().takes = Duration::from_secs(3);
    let mut all = String::new();
    for part in ["one ", "two ", "three ", "four ", "five "] {
        person.types(part);
        all.push_str(part);
        person.driver.wait(PAUSE);
        assert_eq!(person.text(), all);
        person.presses("right");
    }
    person.driver.wait(Duration::from_secs(10));
    assert_eq!(person.disk(), all);
    assert!(!person.sees(&names::FILE_CONFLICT));
}

#[test]
fn a_broken_connection_leaves_the_text() {
    let mut person = Person::writes("");
    person.far.borrow_mut().is_broken = true;
    person.types("one");
    person.driver.wait(PAUSE);
    assert_eq!(
        person.label(&names::FILE_STATUS).as_deref(),
        Some("Save failed")
    );
    // The owner looks for the file meanwhile, and finds nothing.
    person.file(|file, cx| file.tell(FileState::Failed("No connection".into()), cx));
    person.file(|file, cx| file.tell(FileState::Loading, cx));
    person.types(" two");
    person.far.borrow_mut().is_broken = false;
    person.driver.wait(PAUSE);
    assert_eq!(person.disk(), "one two");
    assert!(!person.sees(&names::FILE_STATUS));
}

#[test]
fn a_file_that_can_not_be_read_is_tried_again() {
    let mut person = Person::opens(PATH, "one");
    person.far.borrow_mut().is_broken = true;
    person.file(|file, cx| {
        file.discard();
        file.tell(FileState::Loading, cx);
        let found = FileState::Found {
            content: Content::Text,
            size: 3,
            bytes: Bytes::Loading,
        };
        file.tell(found, cx);
    });
    assert_eq!(
        person.label(&names::FILE_MESSAGE).as_deref(),
        Some("No connection")
    );
    person.far.borrow_mut().is_broken = false;
    person.click(&names::FILE_RETRY);
    assert!(person.sees(&names::EDITOR));
}

#[test]
fn the_person_chooses_between_two_texts() {
    let mut person = Person::writes("one");
    person.types(" mine");
    person.others(Some("other"));
    assert_eq!(
        person.label(&names::FILE_CONFLICT).as_deref(),
        Some("Changed on disk")
    );
    person.driver.wait(PAUSE);
    assert_eq!(person.disk(), "other");
    person.click(&names::FILE_RELOAD);
    person.presses("ctrl-f");
    assert!(!person.sees(&names::FILE_FIND), "the question comes first");
    person.driver.click(&question::NO);
    person.driver.wait(MOMENT);
    person.click(&names::EDITOR);
    assert_eq!(person.text(), "one mine");
    person.click(&names::FILE_OVERWRITE);
    assert_eq!(person.disk(), "one mine");
    assert!(!person.sees(&names::FILE_CONFLICT));

    person.click(&names::EDITOR);
    person.types("!");
    person.others(Some("other again"));
    person.click(&names::FILE_RELOAD);
    person.driver.click(&question::YES);
    person.driver.wait(MOMENT);
    person.click(&names::EDITOR);
    assert_eq!(person.text(), "other again");
    assert!(!person.sees(&names::FILE_CONFLICT));
}

#[test]
fn a_text_that_nobody_changed_follows_the_disk() {
    let mut person = Person::writes("one\ntwo");
    person.others(Some("other"));
    assert_eq!(person.cursor(), "1:6");
    assert_eq!(person.text(), "other");
    person.others(None);
    assert_eq!(
        person.label(&names::FILE_CONFLICT).as_deref(),
        Some("File deleted on disk")
    );
    assert!(!person.sees(&names::FILE_RELOAD));
    assert_eq!(person.text(), "other");
}

#[test]
fn nothing_is_saved_while_the_tab_asks() {
    let mut person = Person::writes("one");
    person.types(" two");
    person.file(FileView::hold);
    person.driver.wait(PAUSE);
    assert_eq!(person.disk(), "one");
    person.file(FileView::let_go);
    assert_eq!(person.disk(), "one two");
    person.types(" three");
    person.file(FileView::hold);
    person.driver.wait(PAUSE);
    person.file(|file, _| file.discard());
    person.closes();
    person.driver.wait(PAUSE);
    assert_eq!(person.disk(), "one two");
}

#[test]
fn lines_end_as_they_did() {
    let mut person = Person::writes("\u{feff}one\r\ntwo");
    person.presses("enter");
    person.types("three");
    person.presses("secondary-s");
    assert_eq!(person.disk(), "\u{feff}one\r\ntwo\r\nthree");
}

#[test]
fn the_keys_move_the_caret_and_change_the_text() {
    let mut person = Person::writes("fn main() {\n    one();\n    two\n}\n");
    person.presses("up up up end");
    assert_eq!(person.cursor(), "2:11");
    person.presses("up");
    assert_eq!(person.cursor(), "1:11");
    person.presses("ctrl-end up up home");
    assert_eq!(person.cursor(), "3:5");
    person.presses("home");
    assert_eq!(person.cursor(), "3:1");
    // It remembers where it was while it goes through a shorter line.
    person.presses("end down up");
    assert_eq!(person.cursor(), "3:8");
    person.types("();");
    // Its language indents by two, whatever the lines around do. So does the original.
    person.presses("enter");
    person.types("x");
    person.presses("tab shift-tab backspace");
    person.types("three();");
    assert_eq!(
        person.text(),
        "fn main() {\n    one();\n    two();\n  three();\n}\n"
    );
    person.presses("ctrl-end up up alt-up");
    person.driver.wait(PAUSE);
    person.presses("ctrl-shift-k");
    assert_eq!(person.text(), "fn main() {\n    one();\n    two();\n}\n");
    person.presses("ctrl-z ctrl-z");
    person.presses("ctrl-shift-z");
    assert_eq!(
        person.text(),
        "fn main() {\n    one();\n  three();\n    two();\n}\n"
    );
}

#[test]
fn new_lines_are_indented_by_the_language() {
    let mut person = Person::opens("a.ts", "if (a) {}\n");
    person.click(&names::EDITOR);
    person.presses("ctrl-home end left enter");
    person.types("f(b,");
    person.presses("enter");
    person.types("c);");
    let after = "if (a) {\n  f(b,\n    c);\n}\n";
    assert_eq!(person.text(), after);
    person.presses("ctrl-z");
    assert_eq!(person.text(), "if (a) {\n  f(b,\n}\n");
}

#[test]
fn lines_are_commented_out_and_back() {
    let code = "const a = (\n  <p>\n    one\n  </p>\n);\n";
    let mut person = Person::opens("a.tsx", code);
    person.click(&names::EDITOR);
    person.presses("ctrl-home ctrl-/");
    let first = "// const a = (\n  <p>\n    one\n  </p>\n);\n";
    assert_eq!(person.text(), first);
    person.presses("ctrl-home ctrl-/");
    assert_eq!(person.text(), code);
    // It would be a text there.
    person.presses("ctrl-home down down ctrl-/");
    let inside = "const a = (\n  <p>\n    {/* one */}\n  </p>\n);\n";
    assert_eq!(person.text(), inside);
    person.presses("ctrl-z");
    assert_eq!(person.text(), code);
    person.presses("ctrl-home shift-end alt-shift-a");
    let block = "/* const a = ( */\n  <p>\n    one\n  </p>\n);\n";
    assert_eq!(person.text(), block);
    person.presses("ctrl-home shift-end alt-shift-a");
    assert_eq!(person.text(), code);

    let mut person = Person::opens("a.json", "{}\n");
    person.click(&names::EDITOR);
    person.presses("ctrl-home ctrl-/ alt-shift-a");
    assert_eq!(person.text(), "{}\n", "it has no comments");
}

#[test]
fn keys_know_the_parts_of_the_code() {
    let mut person = Person::opens("a.ts", "f(one, two);\nif (a) {\nb();\n}\n");
    person.click(&names::EDITOR);
    person.presses("ctrl-home alt-right");
    assert_eq!(person.cursor(), "1:2");
    person.presses("alt-right");
    assert_eq!(person.cursor(), "1:12", "after both brackets");
    person.presses("alt-left");
    assert_eq!(person.cursor(), "1:2");
    person.presses("alt-shift-right");
    assert_eq!(person.selected(), "(one, two)");
    person.presses("left ctrl-shift-\\");
    assert_eq!(person.cursor(), "1:12");
    person.presses("ctrl-|");
    assert_eq!(person.cursor(), "1:2");
    person.presses("right right");
    for wanted in ["one", "(one, two)", "f(one, two)", "f(one, two);"] {
        person.presses("ctrl-i");
        assert_eq!(person.selected(), wanted);
    }
    person.presses("ctrl-i");
    assert_eq!(
        person.selected(),
        "f(one, two);",
        "all of the code is no part"
    );
    person.presses("ctrl-a ctrl-alt-\\");
    let indented = "f(one, two);\nif (a) {\n  b();\n}\n";
    assert_eq!(person.text(), indented);
}

#[test]
fn a_word_is_selected_with_a_key() {
    let mut person = Person::opens("a.txt", &format!("one two\n{}one", "\n".repeat(90)));
    person.click(&names::EDITOR);
    person.presses("ctrl-home right ctrl-d");
    assert_eq!(person.selected(), "one");
    // The next one comes into sight, but only one can be selected.
    person.presses("ctrl-d");
    assert_eq!((&*person.selected(), &*person.cursor()), ("one", "1:4"));
    person.click(&names::EDITOR);
    let line: usize = person.cursor().split(':').next().unwrap().parse().unwrap();
    assert!(line > 50, "the page is still at line {line}");
}

#[test]
fn the_caret_goes_to_another_line_over_wrapped_rows() {
    let mut person = Person::opens("a.md", &format!("one\n{}\ntwo\n", "word ".repeat(300)));
    person.click(&names::FILE_SOURCE);
    person.click(&names::EDITOR);
    person.presses("ctrl-home end ctrl-alt-up");
    assert_eq!(person.cursor(), "1:4", "there is none above");
    person.presses("down");
    assert_eq!(person.cursor(), "2:4");
    person.presses("ctrl-alt-down");
    assert_eq!(person.cursor(), "3:4");
    person.presses("ctrl-alt-up");
    assert!(person.cursor().starts_with("2:"));
    person.presses("ctrl-alt-up");
    assert_eq!(person.cursor(), "1:4");
}

#[test]
fn a_closing_bracket_moves_its_line_back() {
    let mut person = Person::opens("a.nix", "{\n  a = {\n    ");
    person.click(&names::EDITOR);
    person.presses("ctrl-end");
    person.types("}");
    assert_eq!(person.text(), "{\n  a = {\n  }");
    person.presses("ctrl-z");
    assert_eq!(person.text(), "{\n  a = {\n    ");
    person.click(&names::EDITOR);
}

#[test]
fn tab_leaves_the_editor_only_after_escape() {
    let mut person = Person::writes("one");
    person.presses("tab");
    assert_eq!(person.text(), "  one");
    assert!(person.driver.has_focus(&names::EDITOR));
    person.presses("escape escape shift-tab");
    assert!(!person.driver.has_focus(&names::EDITOR));
    assert!(person.file(|file, _| file.is_modified()));
    person.click(&names::EDITOR);
    assert_eq!(person.text(), "  one");
}

#[test]
fn what_was_selected_before_comes_back() {
    let mut person = Person::writes("one two");
    person.driver.wait(PAUSE);
    person.presses("ctrl-home ctrl-d");
    person.driver.wait(PAUSE);
    // Keys that follow each other are one step.
    person.presses("end left left");
    assert_eq!(person.cursor(), "1:6");
    person.presses("ctrl-u");
    assert_eq!(person.cursor(), "1:8");
    person.presses("ctrl-u");
    assert_eq!(person.selected(), "one");
    person.presses("ctrl-u");
    assert_eq!(person.cursor(), "1:1");
    person.presses("alt-u");
    assert_eq!(person.selected(), "one");
    person.types("1");
    person.presses("ctrl-end ctrl-u");
    assert_eq!(person.cursor(), "1:2");
    // There it goes on with what was typed.
    person.presses("ctrl-u");
    assert_eq!(person.selected(), "one");
    person.presses("alt-u");
    assert_eq!(person.text(), "1 two");
}

#[test]
fn a_key_lets_tab_leave_the_editor() {
    let mut person = Person::writes("one");
    person.presses("ctrl-m shift-tab");
    assert!(!person.driver.has_focus(&names::EDITOR));
    person.click(&names::EDITOR);
    person.presses("left shift-tab");
    assert!(!person.driver.has_focus(&names::EDITOR), "it stays so");
    person.click(&names::EDITOR);
    person.presses("ctrl-m tab");
    assert!(person.driver.has_focus(&names::EDITOR));
    assert_eq!(person.text(), "  one");
}

#[test]
fn a_line_is_copied_and_cut_without_being_selected() {
    let mut person = Person::writes("one\ntwo\nthree");
    person.presses("up ctrl-c ctrl-v");
    assert_eq!(person.text(), "one\ntwo\ntwo\nthree");
    person.presses("ctrl-home ctrl-x");
    assert_eq!(person.text(), "two\ntwo\nthree");
    let other = ClipboardItem::new_string("a\r\nb".into());
    person.driver.update(|_, cx| cx.write_to_clipboard(other));
    person.presses("ctrl-home ctrl-v");
    assert_eq!(person.text(), "a\nbtwo\ntwo\nthree");
}

#[test]
fn the_caret_is_followed_and_wrapped_rows_are_rows() {
    let mut person = Person::opens("a.md", "");
    person.click(&names::FILE_SOURCE);
    person.click(&names::EDITOR);
    // Liberation Mono at 12 points is about 7.2 wide, so this needs several rows.
    person.types(&"word ".repeat(100));
    let cursor = person.cursor();
    person.presses("up");
    assert_ne!(person.cursor(), cursor);
    assert!(person.cursor().starts_with("1:"));
    person.presses("down");
    assert_eq!(person.cursor(), cursor);
    person.presses("up home");
    let start = person.cursor();
    person.presses("end home");
    assert_eq!(person.cursor(), start);
    person.presses("home");
    assert_eq!(person.cursor(), "1:1");
    person.presses("ctrl-end");
    for _ in 0..60 {
        person.presses("enter");
    }
    assert_eq!(person.cursor(), "61:1");
    // Going up by a page and down again comes back.
    person.presses("pageup pagedown");
    assert_eq!(person.cursor(), "61:1");
}

#[test]
fn the_mouse_puts_the_caret_and_selects() {
    let mut person = Person::writes("one two\nthree");
    let place = person.driver.find(&names::EDITOR).expect("the editor");
    let at = |x: f32, line: f32| place.origin + point(px(27. + x), px(16. + 17.4 * line + 8.));
    person.driver.click_at(at(7.2 * 4., 0.));
    person.driver.wait(MOMENT);
    assert_eq!(person.cursor(), "1:5");
    person.driver.update(|window, cx| {
        let shift = Modifiers::shift();
        let position = at(7.2 * 2., 1.);
        for event in [
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position,
                modifiers: shift,
                click_count: 1,
                first_mouse: false,
            }),
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: gpui::MouseButton::Left,
                position,
                modifiers: shift,
                click_count: 1,
            }),
        ] {
            window.dispatch_event(event, cx);
        }
    });
    person.types("-");
    assert_eq!(person.text(), "one -ree");
}

#[test]
fn the_preview_shows_what_was_typed() {
    let mut person = Person::opens("a.md", "");
    person.click(&names::FILE_SOURCE);
    person.click(&names::EDITOR);
    person.types("# Title");
    person.click(&names::FILE_PREVIEW);
    assert!(person.sees(&names::MARKDOWN) && !person.sees(&names::FILE_CURSOR));
    person.click(&names::FILE_SOURCE);
    person.click(&names::EDITOR);
    person.presses("ctrl-z");
    assert_eq!(person.text(), "", "what was typed can still be undone");
}

fn find_field() -> Name {
    Names::field(&names::FILE_FIND)
}

impl Person {
    /// What the bar says about the matches.
    fn found(&mut self) -> String {
        let heard = self.driver.heard(&Names::found(&names::FILE_FIND));
        heard.expect("the bar").value.unwrap_or_default()
    }
}

#[test]
fn matches_are_found_and_replaced() {
    let mut person = Person::writes("one two\nOne\nthree one\n");
    person.presses("ctrl-home ctrl-f");
    assert!(person.driver.has_focus(&find_field()));
    assert_eq!(person.found(), "");
    person.types("one");
    assert_eq!(person.found(), "1 of 3");
    assert_eq!(person.cursor(), "1:4");
    person.presses("enter");
    assert_eq!(
        (person.found(), person.cursor()),
        ("2 of 3".into(), "2:4".into())
    );
    person.presses("shift-enter shift-enter");
    assert_eq!(
        (person.found(), person.cursor()),
        ("3 of 3".into(), "3:10".into())
    );
    person.click(&Names::next(&names::FILE_FIND));
    assert_eq!(person.found(), "1 of 3");

    let more = Names::more(&names::FILE_FIND);
    let [replacement, replace, all] = [Names::replacement, Names::replace, Names::replace_all]
        .map(|name| name(&names::FILE_FIND));
    assert!(!person.sees(&replacement));
    person.click(&more);
    person.click(&replacement);
    person.types("1");
    person.click(&replace);
    assert_eq!(
        (person.found(), person.cursor()),
        ("1 of 2".into(), "2:4".into())
    );
    person.click(&all);
    assert_eq!(person.found(), "No matches");
    person.driver.wait(PAUSE);
    assert_eq!(person.disk(), "1 two\n1\nthree 1\n");

    // Escape goes back to the text, where all of them are taken back at once.
    person.presses("escape");
    assert!(!person.sees(&names::FILE_FIND));
    assert!(person.driver.has_focus(&names::EDITOR));
    person.presses("ctrl-z");
    assert_eq!(person.text(), "1 two\nOne\nthree one\n");
}

#[test]
fn a_line_is_gone_to_by_its_number() {
    let mut person = Person::writes(&"some words\n".repeat(200));
    person.presses("ctrl-home down down ctrl-alt-g");
    let field = names::file_line_field(0);
    assert!(person.driver.has_focus(&field));
    let line = person.driver.heard(&field).unwrap().value;
    assert_eq!(line.as_deref(), Some("3"));
    // It replaces what is there.
    person.types("150:4");
    person.presses("enter");
    assert!(!person.sees(&names::file_line(0)));
    assert!(person.driver.has_focus(&names::EDITOR));
    assert_eq!(person.cursor(), "150:5");
    person.types("!");
    person.driver.wait(PAUSE);
    assert_eq!(person.disk().lines().nth(149), Some("some! words"));

    person.presses("ctrl-alt-g");
    person.types("-49");
    person.click(&names::file_line_go(0));
    assert_eq!(person.cursor(), "101:1");
    // Nothing happens to what nobody understands, and with Escape.
    for (written, key) in [("here", "enter"), ("7", "escape")] {
        person.presses("ctrl-alt-g");
        person.types(written);
        person.presses(key);
        assert!(!person.sees(&names::file_line(0)));
        assert_eq!(person.cursor(), "101:1");
        assert!(person.driver.has_focus(&names::EDITOR));
    }
    person.presses("ctrl-alt-g");
    person.click(&names::file_line_close(0));
    assert!(!person.sees(&names::file_line(0)));
}

/// A second row is above the first, and each is about the text from when it was opened.
#[test]
fn a_line_can_be_asked_for_twice() {
    let mut person = Person::writes(&"some words\n".repeat(200));
    let [first, second] = [0, 1].map(names::file_line_field);
    person.presses("ctrl-home down down ctrl-alt-g");
    person.click(&names::EDITOR);
    person.presses("ctrl-home ctrl-alt-g");
    assert!(person.driver.has_focus(&second));
    assert_eq!(
        person.driver.heard(&first).unwrap().value.as_deref(),
        Some("3")
    );
    assert_eq!(
        person.driver.heard(&second).unwrap().value.as_deref(),
        Some("1")
    );
    let top = |person: &mut Person, id| person.driver.find(&names::file_line(id)).unwrap().top();
    assert!(top(&mut person, 1) < top(&mut person, 0));

    person.types("50");
    person.presses("enter");
    assert_eq!(person.cursor(), "50:1");
    assert!(!person.sees(&names::file_line(1)));
    assert!(person.sees(&names::file_line(0)));
    person.click(&first);
    person.presses("ctrl-a");
    person.types("+10");
    person.presses("enter");
    assert_eq!(person.cursor(), "13:1");
    assert!(!person.sees(&names::file_line(0)));
}

#[test]
fn what_is_selected_is_looked_for() {
    let mut person = Person::writes("one two\none");
    person.presses("ctrl-home ctrl-shift-right ctrl-f");
    assert_eq!(person.found(), "1 of 2");
    let field = |person: &mut Person| person.driver.heard(&find_field()).unwrap().value;
    assert_eq!(field(&mut person).as_deref(), Some("one"));
    // It is kept, and F3 needs no bar.
    person.presses("escape f3");
    assert_eq!(person.cursor(), "2:4");
    assert!(!person.sees(&names::FILE_FIND));
    person.presses("ctrl-a ctrl-f");
    assert_eq!(
        field(&mut person).as_deref(),
        Some("one"),
        "several lines don't fit"
    );
    // In the text, Escape closes the bar first.
    person.click(&names::EDITOR);
    person.presses("escape");
    assert!(!person.sees(&names::FILE_FIND));
}

#[test]
fn looking_for_nothing_opens_the_bar() {
    let mut person = Person::writes("one");
    person.presses("f3");
    assert!(person.driver.has_focus(&find_field()));
    // Typing in the text counts again.
    person.types("one");
    assert_eq!(person.found(), "1 of 1");
    person.click(&names::EDITOR);
    person.presses("ctrl-end");
    person.types(" one");
    assert_eq!(person.found(), "2 matches");
}

#[test]
fn the_bar_does_not_hide_the_match() {
    let long = "x".repeat(200);
    let mut person = Person::writes(&format!("{long} one\n\n\n"));
    person.presses("ctrl-home ctrl-f");
    let top = |person: &mut Person| person.driver.find(&names::FILE_FIND).unwrap().top();
    let before = top(&mut person);
    person.types("one");
    person.driver.wait(MOMENT);
    assert!(
        top(&mut person) > before + px(300.),
        "it goes to the bottom"
    );
    // A long page is scrolled instead.
    let mut person = Person::writes(&format!("{}{long} one", "\n".repeat(100)));
    person.presses("ctrl-home ctrl-f");
    person.types("one");
    person.driver.wait(MOMENT);
    assert_eq!(top(&mut person), before);
}

#[test]
fn the_preview_has_no_bar() {
    let mut person = Person::opens("a.md", "one");
    person.presses("ctrl-f");
    assert!(!person.sees(&names::FILE_FIND));
    person.click(&names::FILE_SOURCE);
    person.click(&names::EDITOR);
    person.presses("ctrl-f");
    assert!(person.sees(&names::FILE_FIND));
    person.click(&names::FILE_PREVIEW);
    person.click(&names::FILE_SOURCE);
    assert!(!person.sees(&names::FILE_FIND));
}

fn vim_row(part: &str) -> Name {
    Name::of(names::EDITOR.as_str(), part)
}

impl Person {
    /// Has Vim's keys, and begins in the first line.
    fn uses_vim(text: &str) -> Self {
        let mut person = Self::opens(PATH, text);
        person.file(|file, cx| file.set_vim_keys(true, cx));
        person.click(&names::EDITOR);
        person.types("gg0");
        person
    }

    fn mode(&mut self) -> String {
        let label = self.label(&names::FILE_VIM_MODE).unwrap_or_default();
        label.replace("Vim mode ", "")
    }

    /// The text once it is saved.
    fn saved(&mut self) -> String {
        self.driver.wait(PAUSE);
        self.disk()
    }

    fn said(&mut self) -> Option<String> {
        self.label(&vim_row("vim-message"))
    }
}

#[test]
fn vim_has_modes() {
    let mut person = Person::uses_vim("one two three\nfour\n");
    assert_eq!(person.mode(), "NORMAL");
    person.types("wdw");
    assert_eq!(person.saved(), "one three\nfour\n");
    person.types("cwtwo");
    assert_eq!(person.mode(), "INSERT");
    person.presses("escape");
    assert_eq!(
        (person.mode(), person.cursor()),
        ("NORMAL".into(), "1:7".into())
    );
    person.types("j0.");
    assert_eq!(person.saved(), "one two\ntwo\n");
    // What was removed and what was written are two steps in the original too.
    person.types("uu");
    assert_eq!(person.saved(), "one \nfour\n");
    // A Mac has the same key for it.
    person.driver.press("ctrl-r");
    assert_eq!(person.saved(), "one two\nfour\n");
    person.types("Vj");
    assert_eq!(person.mode(), "VISUAL");
    person.types("d");
    assert_eq!(
        (person.mode(), person.saved()),
        ("NORMAL".into(), String::new())
    );
    person.types("Rab");
    assert_eq!(person.mode(), "REPLACE");
}

#[test]
fn vim_goes_away_with_its_setting() {
    let mut person = Person::uses_vim("one\n");
    person.file(|file, cx| file.set_vim_keys(false, cx));
    assert!(!person.sees(&names::FILE_VIM_MODE));
    person.types("x");
    assert_eq!(person.saved(), "xone\n");
    // It begins anew.
    person.file(|file, cx| file.set_vim_keys(true, cx));
    person.types("i");
    person.file(|file, cx| {
        file.set_vim_keys(false, cx);
        file.set_vim_keys(true, cx);
    });
    assert_eq!(person.mode(), "NORMAL");
}

#[test]
fn vim_finds_and_runs_commands() {
    let mut person = Person::uses_vim("one two\nOne\nthree one\n");
    let field = vim_row("vim-field");
    person.types("/");
    assert!(person.driver.has_focus(&field));
    person.types("one");
    person.presses("enter");
    assert!(!person.sees(&field) && person.driver.has_focus(&names::EDITOR));
    assert_eq!(person.cursor(), "2:1");
    person.types("n");
    assert_eq!(person.cursor(), "3:7");
    person.types("n");
    assert_eq!(person.cursor(), "1:1", "it starts over");

    person.types(":%s/one/1/g");
    person.presses("enter");
    assert_eq!(person.saved(), "1 two\n1\nthree 1\n");
    // All of it is one step.
    person.types("u");
    assert_eq!(person.saved(), "one two\nOne\nthree one\n");

    person.types(":");
    person.presses("up");
    let heard = person.driver.heard(&field).expect("the field");
    assert_eq!(heard.value.as_deref(), Some("%s/one/1/g"));
    person.presses("escape");
    assert!(!person.sees(&field) && person.driver.has_focus(&names::EDITOR));
}

#[test]
fn vim_says_what_is_wrong_for_a_while() {
    let mut person = Person::uses_vim("one\n");
    person.types(":what");
    person.presses("enter");
    assert_eq!(
        person.said().as_deref(),
        Some("Not an editor command \":what\"")
    );
    assert!(person.driver.has_focus(&names::EDITOR));
    person.driver.wait(Duration::from_secs(20));
    assert_eq!(person.said(), None);
}

#[test]
fn vim_records_keys() {
    let mut person = Person::uses_vim("a\nb\nc\nd\n");
    person.types("qaA;");
    assert_eq!(person.said().as_deref(), Some("recording @a"));
    person.presses("escape");
    person.types("jq");
    assert_eq!(person.said(), None);
    person.types("2@a");
    assert_eq!(person.saved(), "a;\nb;\nc;\nd\n");
}

#[test]
fn vim_asks_before_it_replaces() {
    let mut person = Person::uses_vim("a a\na\n");
    person.types(":%s/a/b/gc");
    person.presses("enter");
    let label = person.label(&vim_row("vim-prompt"));
    assert_eq!(label.as_deref(), Some("replace with b (y/n/a/q/l)"));
    person.types("yny");
    assert!(!person.sees(&vim_row("vim-prompt")));
    assert_eq!(person.saved(), "b a\nb\n");
}

#[test]
fn another_editor_has_what_was_yanked() {
    let mut person = Person::uses_vim("one\ntwo\n");
    person.types("yy");
    let file = person.tab.clone();
    person.driver.update(|_, cx| {
        file.update(cx, |tab, _| tab.file.clone())
            .expect("it is open")
            .update(cx, |file, cx| {
                file.set_vim_keys(false, cx);
                file.set_vim_keys(true, cx);
            });
    });
    person.types("jp");
    assert_eq!(person.saved(), "one\ntwo\none\n");
}

#[test]
fn a_dialog_goes_when_another_place_is_clicked() {
    let mut person = Person::uses_vim("one\ntwo\n");
    person.types(":s");
    person.click(&names::EDITOR);
    assert!(!person.sees(&vim_row("vim-field")));
    person.types("kx");
    assert_eq!(person.saved(), "one\nwo\n");
}

#[test]
fn code_goes_sideways_and_words_wrap() {
    let line = "word ".repeat(100);
    for (path, column) in [("a.ts", "1:1"), ("notes.md", "1:")] {
        let mut person = Person::opens(path, &line);
        if path == "notes.md" {
            person.click(&names::FILE_SOURCE);
        }
        person.click(&names::EDITOR);
        person.presses("ctrl-end up");
        let cursor = person.cursor();
        assert_eq!(cursor == "1:1", column == "1:1", "{path}: {cursor}");
    }
}

#[test]
fn a_page_follows_the_disk_in_its_preview() {
    let mut person = Person::opens("a.md", "# One");
    person.others(Some("# Two\n\nmore"));
    assert!(person.sees(&names::MARKDOWN));
    person.others(None);
    assert!(person.sees(&names::FILE_CONFLICT));
    person.others(Some("# Three"));
    assert!(!person.sees(&names::FILE_CONFLICT));
    person.click(&names::FILE_SOURCE);
    person.click(&names::EDITOR);
    assert_eq!(person.text(), "# Three");
}

#[test]
fn the_text_is_searched_without_a_connection() {
    let mut person = Person::writes("disk");
    person.far.borrow_mut().is_broken = true;
    person.presses("ctrl-a");
    person.types("needle needle");
    person.presses("ctrl-home ctrl-f");
    person.types("needle");
    assert_eq!(person.found(), "1 of 2");
    assert_eq!(person.disk(), "disk");
}

#[test]
fn several_lines_are_not_looked_for() {
    let mut person = Person::writes("one\ntwo\none");
    person.presses("ctrl-a ctrl-f");
    let field = person.driver.heard(&find_field()).unwrap().value;
    assert_eq!(field.as_deref().unwrap_or_default(), "");
    person.types("one");
    assert_eq!(person.found(), "1 of 2");
}

#[test]
fn what_is_replaced_is_what_the_bar_shows() {
    let mut person = Person::writes("one two one");
    person.presses("ctrl-home ctrl-f");
    person.types("one");
    person.presses("ctrl-a");
    person.types("two");
    let [more, replacement, all] =
        [Names::more, Names::replacement, Names::replace_all].map(|name| name(&names::FILE_FIND));
    person.click(&more);
    person.click(&replacement);
    person.types("2");
    // The key for the bar goes back to its first field, and selects what is in it.
    person.presses("ctrl-f");
    assert!(person.driver.has_focus(&find_field()));
    person.types("one");
    assert_eq!(person.found(), "2 of 2");
    person.click(&all);
    person.click(&names::EDITOR);
    assert_eq!(person.text(), "2 two 2");
}

#[test]
fn closing_the_bar_goes_back_to_the_text() {
    let mut person = Person::writes("one");
    for width in [1000., 390.] {
        person.driver.resize(size(px(width), px(700.)));
        person.driver.wait(MOMENT);
        person.click(&names::EDITOR);
        person.presses("ctrl-f");
        assert!(person.sees(&names::FILE_FIND), "{width}");
        person.click(&Names::close(&names::FILE_FIND));
        assert!(!person.sees(&names::FILE_FIND), "{width}");
        assert!(person.driver.has_focus(&names::EDITOR), "{width}");
    }
}

#[test]
fn going_to_a_line_leaves_the_bar() {
    let mut person = Person::writes(&"needle\n".repeat(11));
    person.presses("ctrl-home ctrl-f");
    person.types("needle");
    assert_eq!(person.found(), "1 of 11");
    person.click(&names::EDITOR);
    person.presses("ctrl-alt-g");
    person.types("7");
    person.presses("enter");
    assert_eq!(person.cursor(), "7:1");
    assert_eq!(person.found(), "11 matches");
}

/// Until it is read again it can't be told from a folder that took its place.
#[test]
fn a_text_stays_while_its_file_is_away() {
    let mut person = Person::writes("mine");
    person.others(None);
    assert!(person.sees(&names::FILE_CONFLICT));
    assert_eq!(person.text(), "mine");
    person.others(Some("theirs"));
    assert!(!person.sees(&names::FILE_CONFLICT));
    assert_eq!(person.text(), "theirs");
}
