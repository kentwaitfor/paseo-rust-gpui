//! Code and changes of tool calls, used without a window. What is copied is what the original gives for
//! `tests/calls.json`.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    Context, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, Window, div, point, px, size,
};
use paseo_content::changes;
use paseo_content::markdown::prepare::Options;
use paseo_ui::color::Color;
use paseo_ui::content::{
    Choices, Density, Listing, Markdown, Place, Rows, Selection, Tone, Wrapped, selectable,
};
use paseo_ui::driver::Driver;
use paseo_ui::theme::Preference;
use serde_json::Value;

const TOP: f32 = 100.;

fn choices() -> Choices {
    Choices {
        ui: "Sans".into(),
        mono: "Mono".into(),
        syntax: paseo_highlight::Theme::One,
    }
}

/// A message, and below it what a tool call shows.
struct Chat {
    selection: Entity<Selection>,
    message: Entity<Markdown>,
    listing: Entity<Listing>,
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let message = div().h(px(TOP)).child(self.message.clone());
        let shown = div().w(px(800.)).child(message).child(self.listing.clone());
        selectable(&self.selection, shown, cx)
    }
}

struct Person {
    driver: Driver,
    selection: Entity<Selection>,
    listing: Entity<Listing>,
}

impl Person {
    fn reads(rows: Rows) -> Self {
        Self::reads_in(rows, |listing| listing)
    }

    fn reads_in(rows: Rows, look: impl FnOnce(Listing) -> Listing + 'static) -> Self {
        let shown = Rc::new(RefCell::new(None));
        let view = shown.clone();
        let window = size(px(900.), px(700.));
        let driver = Driver::open(window, Preference::Auto, move |_, cx| {
            let selection = cx.new(Selection::new);
            let message =
                cx.new(|cx| {
                    let options = Options::default();
                    Markdown::new("Before **it**", options, choices(), Density::default())
                        .selected_in(&selection, Place::default(), cx)
                });
            let place = Place {
                message: 1,
                part: 0,
            };
            let listing = Listing::new(rows.clone(), choices());
            let listing = cx.new(|cx| look(listing).selected_in(&selection, place, cx));
            *view.borrow_mut() = Some((selection.clone(), listing.clone()));
            Chat {
                selection,
                message,
                listing,
            }
        });
        let (selection, listing) = shown.take().expect("the driver drew it");
        Self {
            driver,
            selection,
            listing,
        }
    }

    fn shows(&mut self, rows: Rows) {
        let listing = self.listing.clone();
        self.driver
            .update(|_, cx| listing.update(cx, |listing, cx| listing.set_rows(rows, cx)));
    }

    fn selected(&mut self) -> Option<String> {
        let selection = self.selection.clone();
        self.driver.update(|_, cx| selection.read(cx).copied())
    }

    /// A place in a line, as far from the start of a text in it as so many letters are wide.
    #[track_caller]
    fn find(&mut self, said: &str, letters: f32) -> Point<Pixels> {
        let listing = self.listing.clone();
        let (_, places) = self
            .driver
            .update(|window, cx| listing.update(cx, |listing, cx| listing.places(window, cx)));
        let found = places
            .iter()
            .find_map(|(text, place)| Some((text, text.find(said)?, place)));
        let (text, at, [x, y, width, height]) =
            found.unwrap_or_else(|| panic!("nothing says {said}"));
        let letter = width / text.chars().count() as f32;
        point(
            px(x + (at as f32 + letters) * letter),
            px(TOP + y + height / 2.),
        )
    }

    fn does(&mut self, event: PlatformInput) {
        self.driver
            .update(|window, cx| window.dispatch_event(event, cx));
    }

    fn drags(&mut self, from: Point<Pixels>, to: Point<Pixels>, click_count: usize) {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        self.does(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position: from,
            modifiers,
            click_count,
            first_mouse: false,
        }));
        self.does(PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(button),
            modifiers,
        }));
        self.does(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position: to,
            click_count,
            modifiers,
        }));
    }

    #[track_caller]
    fn clicks(&mut self, said: &str, times: usize) -> String {
        let place = self.find(said, 0.2);
        self.drags(place, place, times);
        self.copies()
    }

    #[track_caller]
    fn selects(&mut self, from: &str, to: &str) -> String {
        let (from, to) = (self.find(from, 0.), self.find(to, 0.));
        self.drags(from, to, 1);
        self.copies()
    }

    fn copies(&mut self) -> String {
        let keys = if cfg!(target_os = "macos") {
            "cmd-c"
        } else {
            "ctrl-c"
        };
        self.driver.press(keys);
        self.driver
            .update(|_, cx| cx.read_from_clipboard()?.text())
            .unwrap_or_default()
    }
}

fn call(name: &str, field: &str) -> String {
    let calls: Value = serde_json::from_str(include_str!("calls.json")).expect("the calls");
    calls[name][field].as_str().expect("a text").to_owned()
}

fn file(name: &str, first: Option<i64>) -> Person {
    let (text, path) = (call(name, "content"), call(name, "filePath"));
    Person::reads(Rows::file(&text, &path, first))
}

fn change(name: &str) -> Person {
    let lines = changes::parse(&call(name, "unifiedDiff"));
    Person::reads(Rows::change(&lines, &call(name, "filePath")))
}

#[test]
fn lines_with_numbers_are_copied_without_them_and_without_empty_lines() {
    let mut person = file("read-rust", Some(96));
    assert_eq!(person.clicks("text: &str", 2), "text");
    let line = "pub fn count(text: &str) -> HashMap<&str, usize> {\n";
    assert_eq!(person.clicks("text: &str", 3), line);
    let copied = person.selects("std", " = HashMap::new");
    let expected = "std::collections::HashMap;\n\
         /// Counts the words of a text, wherever they are.\n\
         pub fn count(text: &str) -> HashMap<&str, usize> {\n    let mut words";
    assert_eq!(copied, expected);
}

#[test]
fn a_selection_can_start_at_the_numbers() {
    let mut person = file("read-plain", None);
    let start = person.find("name = value", 0.);
    let end = person.find("= value", 0.);
    person.drags(point(px(0.), start.y), end, 1);
    assert_eq!(person.copies(), "name ");
}

#[test]
fn an_empty_line_of_a_file_without_numbers_has_no_height() {
    let mut person = file("write-ts", None);
    let (above, below) = (
        person.find("import", 0.).y,
        person.find("export async", 0.).y,
    );
    assert_eq!(below - above, px(18.));
    let listing = person.listing.clone();
    let ([_, height], _) = person
        .driver
        .update(|window, cx| listing.update(cx, |listing, cx| listing.places(window, cx)));
    assert_eq!(height, 90.);
}

#[test]
fn changed_lines_are_copied_with_their_signs() {
    let mut person = change("edit-diff");
    assert_eq!(person.clicks("function load(path: string):", 2), "function");
    let line = "-export async function load(path: string): Promise<string[]> {\n";
    assert_eq!(person.clicks("function load(path: string):", 3), line);
    let copied = person.selects("+1,8 @@", "it readFile(path, \"");
    let expected = "+1,8 @@\n import { readFile } from \"node:fs/promises\";\n \n\
         -export async function load(path: string): Promise<string[]> {\n-  const text = awa";
    assert_eq!(copied, expected);
}

#[test]
fn a_line_of_a_change_that_is_empty_is_left_out_where_the_file_has_no_colors() {
    let mut person = change("edit-plain");
    let copied = person.selects("encoding: ", "tabbed");
    assert_eq!(copied, "encoding: \"utf8\" });\n\tconst ");
}

#[test]
fn output_is_copied_with_its_empty_lines() {
    let rows = Rows::text(&[("$ ", Tone::Muted), ("ls -a\n\n.git\nsrc\n", Tone::Plain)]);
    let mut person = Person::reads(rows);
    assert_eq!(person.selects("ls", "c"), "ls -a\n\n.git\nsr");
    assert_eq!(person.clicks(".git", 3), ".git");
}

#[test]
fn a_selection_goes_from_a_message_into_a_change() {
    let mut person = change("edit-diff");
    let end = person.find("+1,8", 0.);
    person.drags(point(px(0.), px(2.)), end, 1);
    assert_eq!(person.copies(), "Before **it**\n@@ -1,7 ");
}

#[test]
fn a_selection_in_output_goes_to_its_start_when_it_grows() {
    let output = |text: &'static str| {
        Rows::text(&[
            ("$ ", Tone::Muted),
            ("ls -a", Tone::Plain),
            (text, Tone::Plain),
        ])
    };
    let mut person = Person::reads(output("\n\none two\nthree"));
    assert_eq!(person.selects("ls", "ree"), "ls -a\n\none two\nth");
    person.shows(output("\n\none two\nthree\nfour"));
    assert_eq!(person.copies(), "ls -a");

    // What is selected in the command stays.
    assert_eq!(person.selects("s -a", "a"), "s -");
    person.shows(output("\n\none two\nthree\nfour\nfive"));
    assert_eq!(person.copies(), "s -");

    // Nothing is left of what is in the output alone.
    assert_eq!(person.selects("two", "ree"), "two\nth");
    person.shows(output("\n\none two\nthree\nfour\nfive\nsix"));
    assert_eq!(person.selected(), None);
}

#[test]
fn a_tab_goes_on_to_the_next_of_its_places() {
    let mut person = file("read-plain", None);
    let start = person.find("last line", 0.).x;
    let letter = person.find("last line", 1.).x - start;
    let columns = f32::from(person.find("the middle", 0.).x - start) / f32::from(letter);
    assert!((columns - 24.).abs() < 0.1, "{columns}");
}

#[test]
fn a_long_line_goes_on_in_the_next_one_if_it_may() {
    let long = "word ".repeat(300);
    let rows = Rows::text(&[(&format!("one\n{long}\nlast"), Tone::Plain)]);
    let mut person = Person::reads_in(rows, |listing| {
        listing.wrapped(Wrapped {
            size: None,
            line_height: px(20.),
            color: Color::WHITE,
        })
    });
    let listing = person.listing.clone();
    let (size, places) = person
        .driver
        .update(|window, cx| listing.update(cx, |listing, cx| listing.places(window, cx)));
    let lines = places.len() as f32;
    assert!(lines > 4., "{lines}");
    assert!(size[0] <= 800., "{size:?}");
    assert_eq!(size[1], lines * 20.);
    // A copy has only the line breaks that were there.
    assert_eq!(person.selects("one", "last"), format!("one\n{long}\n"));
}
