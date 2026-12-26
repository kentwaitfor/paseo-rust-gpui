//! Chat text, used without a window. `compare/markdown-actions.ts` shows how the original looks then.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, Subscription, Window, div, point, px, size,
};
use paseo_content::markdown::find::Query;
use paseo_content::markdown::prepare::{Growth, Options};
use paseo_ui::content::{
    Choices, Density, Enlarged, Followed, Markdown, Picture, Place, Press, Selection, selectable,
};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::Preference;

const WIDTH: f32 = 600.;
/// Each text has this much room, so that a test knows where it starts.
const HEIGHT: f32 = 400.;
const SELECTION_BAR: Name = Name::new("selection-bar");

struct Chat {
    selection: Entity<Selection>,
    texts: Vec<Entity<Markdown>>,
    _events: Vec<Subscription>,
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let texts = self
            .texts
            .iter()
            .map(|text| div().h(px(HEIGHT)).child(text.clone()));
        selectable(&self.selection, div().w(px(WIDTH)).children(texts), cx)
    }
}

struct Person {
    driver: Driver,
    selection: Entity<Selection>,
    texts: Vec<Entity<Markdown>>,
    followed: Rc<RefCell<Vec<(Followed, Press)>>>,
    /// How many pictures were pressed to see them larger.
    enlarged: Rc<Cell<usize>>,
}

impl Person {
    fn reads(texts: &[&str]) -> Self {
        Self::reads_as(texts, Density::default())
    }

    fn reads_as(texts: &[&str], density: Density) -> Self {
        let followed = Rc::new(RefCell::new(Vec::new()));
        let shown = Rc::new(RefCell::new(None));
        let enlarged = Rc::new(Cell::new(0));
        let (log, views, count) = (followed.clone(), shown.clone(), enlarged.clone());
        let window = size(px(WIDTH + 100.), px(HEIGHT * texts.len() as f32));
        let texts: Vec<_> = texts.iter().map(|text| (*text).to_owned()).collect();
        let driver = Driver::open(window, Preference::Auto, move |_, cx| {
            let selection = cx.new(Selection::new);
            let texts: Vec<_> = texts
                .iter()
                .enumerate()
                .map(|(message, text)| {
                    let choices = Choices {
                        ui: "Sans".into(),
                        mono: "Mono".into(),
                        syntax: paseo_highlight::Theme::One,
                    };
                    let markdown = Markdown::new(text, Options::default(), choices, density);
                    cx.new(|cx| markdown.selected_in(&selection, Place { message, part: 0 }, cx))
                })
                .collect();
            let events = texts.iter().flat_map(|text| {
                let (log, count) = (log.clone(), count.clone());
                [
                    cx.subscribe(text, move |_, _, event: &(Followed, Press), _| {
                        log.borrow_mut().push(event.clone());
                    }),
                    cx.subscribe(text, move |_, _, _: &Enlarged, _| {
                        count.set(count.get() + 1)
                    }),
                ]
            });
            let events = events.collect();
            views.replace(Some((selection.clone(), texts.clone())));
            Chat {
                selection,
                texts,
                _events: events,
            }
        });
        let (selection, texts) = shown.take().expect("it was made");
        Self {
            driver,
            selection,
            texts,
            followed,
            enlarged,
        }
    }

    /// Gives a picture to the first message, or tells it that there is none.
    fn gets_picture(&mut self, source: &str, file: Option<&str>) {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures");
        let text = self.texts[0].clone();
        self.driver.update(|_, cx| {
            let picture = file.map_or(Picture::Unavailable, |file| {
                let bytes = fs::read(folder.join(file)).expect("a picture");
                Picture::read(bytes, &cx.svg_renderer())
            });
            text.update(cx, |text, cx| text.set_picture(source, picture, cx));
        });
    }

    /// Gives the first message more text, or another one.
    fn gets_text(&mut self, source: &str) {
        let text = self.texts[0].clone();
        self.driver.update(|_, cx| {
            text.update(cx, |text, cx| {
                text.set_source(source, Growth::Growing, Options::default(), cx);
            });
        });
    }

    fn finds_picture(&mut self, number: usize) -> Point<Pixels> {
        let text = self.texts[0].clone();
        self.driver
            .update(|window, cx| text.read(cx).picture_at(number, WIDTH, window, cx))
    }

    fn missing(&mut self) -> Vec<String> {
        let text = self.texts[0].clone();
        self.driver.update(|_, cx| text.read(cx).missing_pictures())
    }

    fn clicks_at(&mut self, place: Point<Pixels>) {
        self.presses(place, 1, Modifiers::default());
        self.lets_go(place);
    }

    /// Where a text starts, in the first message that has it.
    #[track_caller]
    fn find(&mut self, said: &str) -> Point<Pixels> {
        let texts = self.texts.clone();
        let place = self.driver.update(|window, cx| {
            texts.iter().enumerate().find_map(|(at, text)| {
                let place = text.read(cx).place_of(said, WIDTH, window, cx)?;
                Some(place + point(px(0.), px(HEIGHT * at as f32)))
            })
        });
        place.unwrap_or_else(|| panic!("nothing says {said}"))
    }

    /// Goes to the next thing with the keyboard, as the app does.
    fn goes_on(&mut self) {
        self.driver.press("tab");
        self.driver.update(|window, cx| window.focus_next(cx));
        self.driver.wait(Duration::from_millis(20));
    }

    fn does(&mut self, event: impl Into<PlatformInput>) {
        let event = event.into();
        self.driver
            .update(|window, cx| window.dispatch_event(event, cx));
    }

    fn presses(&mut self, position: Point<Pixels>, click_count: usize, modifiers: Modifiers) {
        self.does(PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        }));
    }

    fn moves(&mut self, position: Point<Pixels>, pressed_button: Option<MouseButton>) {
        let modifiers = Modifiers::default();
        self.does(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers,
        }));
    }

    fn lets_go(&mut self, position: Point<Pixels>) {
        self.does(PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            ..MouseUpEvent::default()
        }));
    }

    #[track_caller]
    fn clicks(&mut self, said: &str, times: usize) {
        let place = self.find(said) + point(px(1.), px(0.));
        self.presses(place, times, Modifiers::default());
        self.lets_go(place);
    }

    /// Holds the mouse from where one text starts to where another one does.
    #[track_caller]
    fn selects(&mut self, from: &str, to: &str) {
        let (from, to) = (self.find(from), self.find(to));
        self.presses(from, 1, Modifiers::default());
        self.moves(to, Some(MouseButton::Left));
        self.lets_go(to);
    }

    /// Has only fingers to point with.
    fn on_a_phone(mut self) -> Self {
        self.driver.update(|_, cx| cx.set_global(Pointer::Finger));
        self
    }

    /// Rests a finger on a text, and lifts it from another one.
    #[track_caller]
    fn rests(&mut self, on: &str, until: &str) {
        let inside = point(px(2.), px(4.));
        let (on, until) = (self.find(on) + inside, self.find(until) + inside);
        self.driver.touch(on, &[], Duration::ZERO);
        self.driver.wait(Duration::from_millis(501));
        self.driver.go_on(until);
        assert!(!self.has_bar(), "it is there while a finger moves");
        self.driver.lift(false);
        self.driver.wait(Duration::ZERO);
    }

    fn taps(&mut self, on: &str) {
        let place = self.find(on) + point(px(2.), px(4.));
        self.driver.touch(place, &[], Duration::ZERO);
        self.driver.lift(false);
        // The next one is not a double tap.
        self.driver.wait(Duration::from_secs(1));
    }

    fn has_bar(&mut self) -> bool {
        self.driver.find(&SELECTION_BAR).is_some()
    }

    /// Presses a button of the bar.
    #[track_caller]
    fn chooses(&mut self, name: &str) -> Option<String> {
        self.driver.click(&Name::of("selection", name));
        self.clipboard()
    }

    fn copies(&mut self) -> Option<String> {
        let keys = if cfg!(target_os = "macos") {
            "cmd-c"
        } else {
            "ctrl-c"
        };
        self.driver.press(keys);
        self.clipboard()
    }

    fn selection_now(&mut self) -> Option<String> {
        let selection = self.selection.clone();
        self.driver.update(|_, cx| selection.read(cx).copied())
    }

    fn clipboard(&mut self) -> Option<String> {
        self.driver.update(|_, cx| cx.read_from_clipboard()?.text())
    }
}

#[test]
fn a_selection_is_copied_as_markdown() {
    let mut person = Person::reads(&["One **strong** word\n\n- and a `list`\n- of two"]);
    assert_eq!(person.copies(), None);
    person.selects("strong", "of two");
    assert_eq!(
        person.copies().as_deref(),
        Some("**strong** word\n\n- and a `list`")
    );
    // It works as well from the end to the start.
    person.selects("word", "One");
    assert_eq!(person.copies().as_deref(), Some("One **strong**"));
    // A click elsewhere ends it, and then nothing new is copied.
    person.clicks("word", 1);
    assert_eq!(person.copies().as_deref(), Some("One **strong**"));
}

#[test]
fn a_selection_grows_by_words_and_lines_after_more_clicks() {
    let mut person = Person::reads(&["One two three\n\nFour\n\n```\nfive six\nseven\n```"]);
    person.clicks("two", 2);
    assert_eq!(person.copies().as_deref(), Some("two"));
    person.clicks("two", 3);
    assert_eq!(person.copies().as_deref(), Some("One two three"));
    person.clicks("six", 3);
    assert_eq!(person.copies().as_deref(), Some("five six"));

    let (start, end) = (
        person.find("two") + point(px(1.), px(0.)),
        person.find("three") + point(px(1.), px(0.)),
    );
    person.presses(start, 2, Modifiers::default());
    person.moves(end, Some(MouseButton::Left));
    assert_eq!(person.copies().as_deref(), Some("two three"));
    person.lets_go(end);
}

#[test]
fn shift_moves_the_end_of_a_selection() {
    let mut person = Person::reads(&["One two three four"]);
    person.selects("two", "three");
    let end = person.find("four");
    person.presses(end, 1, Modifiers::shift());
    person.lets_go(end);
    assert_eq!(person.copies().as_deref(), Some("two three"));
}

#[test]
fn a_selection_goes_across_messages() {
    let mut person = Person::reads(&["First\n\nmessage", "Second message", "Third"]);
    person.selects("message", "Third");
    assert_eq!(
        person.copies().as_deref(),
        Some("message\n\nSecond message")
    );
}

#[test]
fn a_finger_that_rests_selects_words() {
    let mut person = Person::reads(&["One **two** three\n\nfour"]).on_a_phone();
    person.rests("two", "two");
    assert_eq!(person.chooses("copy").as_deref(), Some("two"));
    assert!(!person.has_bar(), "it is there after a choice");
    // What is selected stays, and a tap on it brings the bar back.
    person.taps("two");
    assert_eq!(person.chooses("copy").as_deref(), Some("two"));
    // A finger on the short word would take one of its ends.
    person.taps("four");
    person.rests("two", "three");
    let copied = person.chooses("copy-markdown");
    assert_eq!(copied.as_deref(), Some("**two** three"));
    person.taps("four");
    person.rests("two", "four");
    assert_eq!(person.chooses("copy").as_deref(), Some("two three\n\nfour"));
    person.taps("One");
    assert!(!person.has_bar(), "a tap elsewhere ends the selection");
    assert_eq!(person.selection_now(), None);
}

#[test]
fn a_finger_moves_the_ends_of_a_selection() {
    let mut person = Person::reads(&["One two three four five"]).on_a_phone();
    person.rests("three", "three");
    let height = px(10.);
    // From the middle of the handle, or a little beside it.
    let (end, five) = (person.find("four"), person.find("five"));
    person
        .driver
        .touch(end + point(px(3.), height * 2.), &[], Duration::ZERO);
    person.driver.go_on(five + point(px(3.), height * 2.));
    assert!(!person.has_bar(), "it is there while a finger moves");
    person.driver.lift(false);
    assert_eq!(person.selection_now().as_deref(), Some("three four"));
    let (start, one) = (person.find("three"), person.find("One"));
    person
        .driver
        .touch(start - point(px(3.), px(0.)), &[], Duration::ZERO);
    person.driver.go_on(one - point(px(3.), px(0.)));
    person.driver.lift(false);
    assert_eq!(
        person.chooses("copy").as_deref(),
        Some("One two three four")
    );
}

#[test]
fn select_all_takes_the_whole_message() {
    let texts = ["One\n\n- two\n- three", "Another"];
    let mut person = Person::reads(&texts).on_a_phone();
    person.rests("two", "two");
    person.chooses("select-all");
    assert!(person.has_bar(), "there is more to choose");
    assert_eq!(person.chooses("copy-markdown").as_deref(), Some(texts[0]));
    // The end of the selection is the closest text, but the finger is not on it.
    let below = person.find("three") + point(px(2.), px(100.));
    person.driver.touch(below, &[], Duration::ZERO);
    person.driver.lift(false);
    assert_eq!(person.selection_now(), None);
    person.driver.wait(Duration::from_secs(1));
    // A mouse has neither.
    person.driver.update(|_, cx| cx.set_global(Pointer::Mouse));
    person.clicks("two", 2);
    assert!(!person.has_bar());
}

#[test]
fn a_finger_that_rests_on_a_link_asks_for_its_menu() {
    let mut person = Person::reads(&["A [page](https://example.com) here"]).on_a_phone();
    let link = person.find("page") + point(px(2.), px(4.));
    person.driver.rest_at(link);
    assert!(matches!(
        person.followed.borrow().as_slice(),
        [(_, Press::Menu(_))]
    ));
    assert_eq!(person.selection_now(), None);
}

#[test]
fn a_match_tells_where_it_starts() {
    let text = "One two\n\nthree **Two**\n\n| a | two |\n|---|---|\n";
    let mut person = Person::reads(&["nothing", text]);
    let selection = person.selection.clone();
    let place = Place {
        message: 1,
        part: 0,
    };
    let query = Query::new("two").unwrap();
    let tops = person.driver.update(|_, cx| {
        let matches = selection.read(cx).matches(place, &query);
        selection.update(cx, |selection, cx| {
            selection.mark(matches.last().cloned(), cx)
        });
        let tops = matches.iter().map(|found| selection.read(cx).top_of(found));
        tops.collect::<Option<Vec<_>>>().expect("they were drawn")
    });
    let first = person.find("One").y;
    assert_eq!(tops.len(), 3);
    assert!(tops[0] < first && first - tops[0] < px(20.));
    // The next one is a line and the space between two paragraphs below it.
    assert!(tops[1] - tops[0] > px(20.) && tops[2] - tops[1] > px(20.));
}

#[test]
fn links_tell_when_they_are_pressed() {
    let mut person = Person::reads(&[
        "See [a page](https://a.b/c) or [a script](javascript:x) or [a file](src/a.rs)",
    ]);
    person.clicks("a page", 1);
    person.clicks("a script", 1);
    person.clicks("a file", 1);
    let urls: Vec<_> = person
        .followed
        .take()
        .into_iter()
        .map(|(link, _)| link.url)
        .collect();
    assert_eq!(urls, ["https://a.b/c", "src/a.rs"]);

    // A link that the mouse left again is not followed, and nothing is selected.
    let (link, away) = (person.find("page"), person.find("or"));
    person.presses(link, 1, Modifiers::default());
    person.moves(away, Some(MouseButton::Left));
    person.lets_go(away);
    assert_eq!(person.followed.take(), []);
    assert_eq!(person.copies(), None);

    person.does(PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Right,
        position: link,
        ..MouseDownEvent::default()
    }));
    assert_eq!(person.followed.take()[0].1, Press::Menu(link));
    person.driver.rest_at(link);
    let followed = person.followed.take();
    assert_eq!(followed.len(), 1);
    assert_eq!(followed[0].1, Press::Menu(link));
}

#[test]
fn a_link_says_where_it_leads_after_a_while() {
    let mut person = Person::reads(&["\n\nSee [a page](https://a.b/c) and https://a.b/d"]);
    let tooltip = |number| Name::of("link-tooltip", format!("0-0-{number}"));
    let place = person.find("a page") + point(px(1.), px(0.));
    person.moves(place, None);
    person.driver.wait(Duration::from_millis(390));
    assert_eq!(person.driver.find(&tooltip(0)), None);
    person.driver.wait(Duration::from_millis(20));
    let shown = person.driver.find(&tooltip(0)).expect("the tooltip");
    // It has no room above.
    assert!(shown.top() > place.y);
    let place = person.find("https://a.b/d") + point(px(1.), px(0.));
    person.moves(place, None);
    person.driver.wait(Duration::from_millis(80));
    assert_eq!(person.driver.find(&tooltip(0)), None);
    // This one says it already.
    person.driver.wait(Duration::from_secs(1));
    assert_eq!(person.driver.find(&tooltip(1)), None);
}

#[test]
fn code_and_quotes_have_a_button_that_copies() {
    let mut person =
        Person::reads(&["```rs\nfn a() {}\n```\n\n> Some *quoted* text\n>\n> > and more"]);
    let button = |number| Name::of("block-copy", format!("0-0-{number}"));
    let label =
        |person: &mut Person, number| person.driver.heard(&button(number)).unwrap().label.unwrap();
    assert_eq!(label(&mut person, 0), "Copy code");
    person.driver.click(&button(0));
    assert_eq!(person.clipboard().as_deref(), Some("fn a() {}"));
    assert_eq!(label(&mut person, 0), "Copied");
    person.driver.wait(Duration::from_millis(1510));
    assert_eq!(label(&mut person, 0), "Copy code");

    // The inner quote ends first.
    assert_eq!(label(&mut person, 1), "Copy quote");
    person.driver.click(&button(1));
    assert_eq!(person.clipboard().as_deref(), Some("and more"));
    person.driver.click(&button(2));
    assert_eq!(
        person.clipboard().as_deref(),
        Some("Some _quoted_ text\n\n> and more")
    );
    // Pressing them selects nothing.
    assert_eq!(
        person.copies().as_deref(),
        Some("Some _quoted_ text\n\n> and more")
    );
}

/// From a browser test of the original, `assistant-selection-copy.spec.ts`.
#[test]
fn the_button_that_copies_covers_no_code() {
    for is_narrow in [false, true] {
        let density = Density {
            is_narrow,
            ..Density::default()
        };
        // It has no place to break, so it fills its lines.
        let parts: Vec<_> = (100..250).map(|number| format!("x{number}")).collect();
        let code = parts.concat();
        let mut person = Person::reads_as(&[&format!("```\n{code}\n```")], density);
        let start = person.find(&parts[0]);
        let button = person.driver.find(&Name::of("block-copy", "0-0-0"));
        let button = button.expect("the button");
        let places: Vec<_> = parts.iter().map(|part| person.find(part)).collect();
        assert!(places.iter().any(|place| place.y > start.y + px(1.)));
        if is_narrow {
            assert!(start.y >= button.bottom(), "{start:?} {button:?}");
        } else {
            // Of the last part that begins in a line, some letters follow.
            let right = places.iter().map(|place| place.x).max();
            assert!(right < Some(button.left()), "{right:?} {button:?}");
        }
    }
}

/// From a browser test of the original, `assistant-selection-copy.spec.ts`.
#[test]
fn a_quote_is_copied_without_what_is_around_it() {
    let body = "Draft for the team: **ship it** with [the notes](https://example.com/notes).\n\n\
        > Nested reply.\n\n```ts\nconst quoted = 1;\n```\n\n\
        ```mermaid\nflowchart LR\n  Start --> Done\n```\n\nThanks!";
    let quoted = |line: &str| match line {
        "" => ">\n".to_owned(),
        line => format!("> {line}\n"),
    };
    let quote: String = body.split('\n').map(quoted).collect();
    let text = format!(
        "Text before the quote.\n\n{quote}\n> [!NOTE]\n> Heads up before you paste.\n\nText after the quote."
    );
    let mut person = Person::reads(&[&text]);
    let mut copied = Vec::new();
    for number in 0.. {
        let button = Name::of("block-copy", format!("0-0-{number}"));
        let Some(heard) = person.driver.heard(&button) else {
            break;
        };
        person.driver.click(&button);
        copied.push((heard.label.unwrap(), person.clipboard().unwrap()));
    }
    let copied: Vec<_> = copied
        .iter()
        .map(|(label, text)| (label.as_str(), text.as_str()))
        .collect();
    assert_eq!(
        copied,
        [
            ("Copy quote", "Nested reply."),
            ("Copy code", "const quoted = 1;"),
            ("Copy code", "flowchart LR\n  Start --> Done"),
            ("Copy quote", body),
        ]
    );
}

#[test]
fn a_wide_table_moves_sideways_only() {
    let cells = |text: &str| format!("|{}\n", format!(" {text} |").repeat(12));
    let table = cells("headings") + &cells("-") + &cells("contents");
    let mut person = Person::reads(&[&table]);
    let place = point(px(20.), px(20.));
    person.moves(place, None);
    let mut after = |x: f32, y: f32| {
        person.does(PlatformInput::Scroll(ScrollEvent {
            position: place,
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            ..ScrollEvent::default()
        }));
        let table = person.texts[0].clone();
        person.driver.update(|_, cx| table.read(cx).scrolled(0))
    };
    assert_eq!(after(-50., 10.), 50.);
    // The chat scrolls then.
    assert_eq!(after(10., -200.), 50.);
    assert_eq!(after(500., 0.), 0.);
    let end = after(-1e6, 0.);
    assert!(end > 50. && end < 1e5, "{end}");
}

#[test]
fn a_formula_is_copied_as_it_was_written() {
    let mut person = Person::reads(&["One $a^2 + b$ two\n\n$$\n\\frac{1}{2}\n$$\n\nThree"]);
    person.selects("One", "two");
    assert_eq!(person.copies().as_deref(), Some("One $a^2 + b$"));
    person.selects("two", "Three");
    assert_eq!(
        person.copies().as_deref(),
        Some("two\n\n$$\n\\frac{1}{2}\n$$")
    );
}

#[test]
fn a_formula_with_a_mistake_is_shown_as_it_was_written() {
    let mut person = Person::reads(&["One $\\frac{1}{$ two\n\n$$\n\\left( x\n$$"]);
    person.find("\\frac{1}{");
    person.find("\\left( x");
}

#[test]
fn a_formula_in_the_middle_of_a_text_has_its_own_line() {
    let mut person = Person::reads(&["One $$x$$ two $y$ three"]);
    let [one, two, three] = ["One", "two", "three"].map(|said| person.find(said));
    assert!(two.y > one.y + px(40.), "{one:?} {two:?}");
    assert_eq!((two.x, two.y), (one.x, three.y));
}

#[test]
fn a_wide_formula_moves_sideways() {
    let formula = format!("$$\n{}x\n$$", "abc + ".repeat(40));
    let mut person = Person::reads(&[&formula]);
    let place = point(px(20.), px(20.));
    person.moves(place, None);
    person.does(PlatformInput::Scroll(ScrollEvent {
        position: place,
        delta: ScrollDelta::Pixels(point(px(-50.), px(0.))),
        ..ScrollEvent::default()
    }));
    let text = person.texts[0].clone();
    let moved = person.driver.update(|_, cx| text.read(cx).scrolled(0));
    assert_eq!(moved, 50.);
}

#[test]
fn formulas_that_nobody_would_write_do_no_harm() {
    let deep = format!("{}x{}", "{".repeat(3000), "}".repeat(3000));
    let roots = format!("{}x{}", "\\sqrt{".repeat(300), "}".repeat(300));
    let unknown = "\\what ".repeat(200);
    let formulas = [
        "",
        " ",
        "\\",
        "\\\\",
        "^",
        "_^",
        "{}",
        "x^{}_{}",
        "\\frac{}{}",
        "\\sqrt[]{}",
        "\\left. \\right.",
        "\\def\\a{\\a\\a}\\a",
        "\\rule{99999em}{99999em}",
        "\\kern{-9999em}x",
        "\\begin{matrix}\\end{matrix}",
        "\\begin{array}{ccc}\\end{array}",
        "\\color{nothing}x",
        "\\tag{1}\\tag{2}",
        "\\text{日本語 😀 é \\what}",
        "日本語",
        "\u{200b}",
        "\\href{javascript:alert(1)}{x}",
        "%",
        "&",
        "#1",
        &deep,
        &roots,
        &unknown,
    ];
    for formula in formulas {
        let text = format!("In ${formula}$ a line\n\n$$\n{formula}\n$$\n\nEnd");
        let mut person = Person::reads(&[&text]);
        person.find("End");
    }
}

#[test]
fn a_picture_is_waited_for_and_then_opens_when_it_is_pressed() {
    let mut person =
        Person::reads(&["One ![a](a.png) and ![b](<b c.png>) and [![a](a.png)](https://a.b) here"]);
    assert_eq!(person.missing(), ["a.png", "b c.png"]);
    let place = person.finds_picture(0);
    person.clicks_at(place);
    assert_eq!(person.enlarged.get(), 0);

    let after = person.find("here");
    person.gets_picture("a.png", Some("wide.png"));
    assert_eq!(person.missing(), ["b c.png"]);
    // It is wider than the empty square was.
    assert!(person.find("here").x > after.x);
    let place = person.finds_picture(0);
    person.clicks_at(place);
    assert_eq!(person.enlarged.get(), 1);
    // A press that ends elsewhere does nothing, and one with a link follows it.
    person.presses(place, 1, Modifiers::default());
    person.lets_go(after);
    let linked = person.finds_picture(2);
    person.clicks_at(linked);
    assert_eq!(person.enlarged.get(), 1);
    assert_eq!(person.followed.take()[0].0.url, "https://a.b");
}

#[test]
fn the_keyboard_goes_through_links_pictures_and_buttons() {
    let text = "A [first *link*](https://a.b/c) here\n\n> [In a quote](src/a.rs:4)\n\n![a cat](a.png)\n\n[](https://no.where)";
    let mut person = Person::reads(&[text]);
    person.gets_picture("a.png", Some("wide.png"));
    let name = |kind: &str, number: usize| Name::of(kind, format!("0-0-{number}"));
    let link = |number| name("link", number);

    person.goes_on();
    assert!(person.driver.has_focus(&link(0)));
    let heard = person.driver.heard(&link(0)).unwrap();
    assert_eq!(
        (&*heard.role, heard.label.as_deref()),
        ("Link", Some("first link"))
    );
    assert!(person.driver.find(&name("link-tooltip", 0)).is_some());
    person.driver.press("space");
    assert_eq!(person.followed.borrow().len(), 0);
    person.driver.press("enter");
    let (followed, press) = person.followed.take().remove(0);
    assert_eq!(followed.url, "https://a.b/c");
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    assert_eq!(press, Press::Click { button, modifiers });
    person.driver.wait(Duration::from_millis(400));
    assert_eq!(person.driver.find(&name("link-tooltip", 0)), None);

    // The button of a quote is before what the quote says.
    person.goes_on();
    assert!(person.driver.has_focus(&name("block-copy", 0)));
    person.goes_on();
    assert!(person.driver.has_focus(&link(1)));
    person.goes_on();
    assert!(person.driver.has_focus(&name("picture", 0)));
    assert_eq!(
        person.driver.heard(&name("picture", 0)).unwrap().label,
        Some("a cat".into())
    );
    person.driver.press("enter");
    person.driver.press("space");
    assert_eq!(person.enlarged.get(), 2);

    // After a click, it goes on from there.
    person.clicks("first", 1);
    person.followed.take();
    person.goes_on();
    assert!(person.driver.has_focus(&name("block-copy", 0)));
}

#[test]
fn a_wide_table_moves_to_the_link_that_the_keyboard_is_on() {
    let cells = |said: &str| format!("|{}\n", format!("{said}|").repeat(30));
    let last = "|x".repeat(29) + "|[far](https://a.b)|\n";
    let mut person = Person::reads(&[&(cells("headings") + &cells("-") + &last)]);
    let table = person.texts[0].clone();
    person.goes_on();
    let scrolled = person.driver.update(|_, cx| table.read(cx).scrolled(0));
    assert!(scrolled > 0.);
    let far = person.driver.find(&Name::of("link", "0-0-0")).unwrap();
    assert!(far.right() <= px(WIDTH), "{far:?}");
}

#[test]
fn a_missing_picture_is_replaced_by_its_description() {
    let mut person = Person::reads(&["See ![a *cat*](cat.png) here"]);
    person.selects("See", "here");
    person.gets_picture("cat.png", None);
    // The selection ended, because the text is another one now.
    assert_eq!(person.copies(), None);
    assert!(person.missing().is_empty());
    person.selects("See", "here");
    assert_eq!(person.copies().as_deref(), Some("See a cat"));
}

#[test]
fn a_picture_is_copied_with_the_address_that_somebody_wrote() {
    let mut person = Person::reads(&["One\n\n![a](<b c.svg>)"]);
    person.gets_picture("b c.svg", Some("icon.svg"));
    let start = person.find("One");
    let end = person.finds_picture(0) + point(px(10.), px(0.));
    person.presses(start, 1, Modifiers::default());
    person.moves(end, Some(MouseButton::Left));
    person.lets_go(end);
    assert_eq!(person.copies().as_deref(), Some("One\n\n![a](b c.svg)"));
}

#[test]
fn a_moving_picture_goes_on_by_itself() {
    let mut person = Person::reads(&["![a](a.gif)"]);
    person.gets_picture("a.gif", Some("moving.gif"));
    let moved = |person: &mut Person| {
        let text = person.texts[0].clone();
        person.driver.update(|_, cx| text.read(cx).moved_for())
    };
    let millis = Duration::from_millis;
    person.driver.wait(millis(210));
    assert_eq!(moved(&mut person), millis(200));
    person.driver.wait(millis(45));
    assert_eq!(moved(&mut person), millis(250));
}

#[test]
fn a_growing_text_keeps_what_is_selected_before_its_end() {
    let mut person = Person::reads(&["One two\n\nThree fo"]);
    person.selects("two", "fo");
    person.gets_text("One two\n\nThree four **fi");
    // As in a browser, a text that changed is not selected anymore.
    assert_eq!(person.copies().as_deref(), Some("two"));
    person.selects("One", "two");
    person.gets_text("One two\n\nThree four **five** six");
    assert_eq!(person.copies().as_deref(), Some("One"));

    // Somebody can go on with a selection while the text grows.
    let start = person.find("two");
    person.presses(start, 1, Modifiers::default());
    let end = person.find("four");
    person.moves(end, Some(MouseButton::Left));
    person.gets_text("One two\n\nThree four **five** six seven");
    let end = person.find("seven");
    person.moves(end, Some(MouseButton::Left));
    person.lets_go(end);
    assert_eq!(
        person.copies().as_deref(),
        Some("two\n\nThree four **five** six")
    );
}

#[test]
fn a_growing_text_keeps_its_pictures_and_buttons() {
    let mut person = Person::reads(&["```\na\n```\n\n![a](a.png) and"]);
    person.gets_picture("a.png", Some("wide.png"));
    let button = Name::of("block-copy", "0-0-0");
    person.driver.click(&button);
    person.gets_text("```\na\n```\n\n![a](a.png) and ![b](b.png)");
    assert_eq!(person.missing(), ["b.png"]);
    let label = person.driver.heard(&button).unwrap().label;
    assert_eq!(label.as_deref(), Some("Copied"));
    let place = person.finds_picture(0);
    person.clicks_at(place);
    assert_eq!(person.enlarged.get(), 1);
}

#[test]
fn a_growing_table_stays_where_it_was_moved_to() {
    let cells = |text: &str| format!("|{}\n", format!(" {text} |").repeat(12));
    let table = cells("headings") + &cells("-") + &cells("contents");
    let mut person = Person::reads(&[&table]);
    let place = point(px(20.), px(20.));
    person.moves(place, None);
    person.does(PlatformInput::Scroll(ScrollEvent {
        position: place,
        delta: ScrollDelta::Pixels(point(px(-50.), px(0.))),
        ..ScrollEvent::default()
    }));
    person.gets_text(&(table + &cells("more") + "\nAfter"));
    let text = person.texts[0].clone();
    let scrolled = person.driver.update(|_, cx| text.read(cx).scrolled(0));
    assert_eq!(scrolled, 50.);
}

#[test]
fn an_unfinished_link_leads_nowhere() {
    let mut person = Person::reads(&[""]);
    person.gets_text("See [a page](https://a.");
    person.clicks("a page", 1);
    assert_eq!(person.followed.take(), []);
    person.gets_text("See [a page](https://a.b)");
    person.clicks("a page", 1);
    assert_eq!(person.followed.take()[0].0.url, "https://a.b");
}

#[test]
fn what_an_agent_writes_comes_at_an_even_pace() {
    let mut person = Person::reads(&["Hello"]);
    let text = person.texts[0].clone();
    let whole = "Hello, this is a long answer that arrives all at once";
    person.driver.update(|window, cx| {
        text.update(cx, |text, cx| {
            let options = Options::default();
            text.grow(whole, Growth::Growing, options, window, cx);
        });
    });
    let mut shown = |wait: u64| {
        person.driver.wait(Duration::from_millis(wait));
        let text = person.texts[0].clone();
        person.driver.update(|_, cx| text.read(cx).source())
    };
    let mut last = shown(0).len();
    let mut steps = 0;
    while last < whole.len() {
        let now = shown(17);
        assert!(whole.starts_with(&now));
        assert!(now.len() > last && now.len() <= last + 6, "{now}");
        last = now.len();
        steps += 1;
    }
    assert!(steps > 10, "{steps}");
}

#[test]
fn a_line_can_end_between_a_long_link_and_what_follows() {
    let mut breaks = 0;
    for length in 40..110 {
        let mut person = Person::reads(&[&format!(
            "a [{}Z](https://example.com),,,, or",
            "n".repeat(length)
        )]);
        let (link, after) = (person.find("Z"), person.find(",,,, or"));
        if after.y > link.y {
            assert_eq!(after.x, px(0.), "{length}");
            breaks += 1;
        }
    }
    assert!(breaks > 0, "no commas came to another line");
}

/// From a browser test of the original, `inline-code-wrap.spec.ts`.
#[test]
fn inline_code_goes_to_the_next_line_after_chinese_marks() {
    let settings = [
        "config.json",
        "WORKER_NODES=3",
        "NUM_GPUS=16",
        "BATCH_SIZE=960",
        "NUM_STEPS=70",
        "PRECISION_BF16=1",
        "CACHE_RECOMPUTE=0",
        "MAX_OFFLOAD_LAYERS=40",
    ];
    let [first, rest @ ..] = settings.map(|setting| format!("`{setting}`"));
    let text = format!("- **Check A**：{first} 已落盘，{}", rest.join("、"));
    let mut person = Person::reads(&[&text]);
    let mut lines = Vec::new();
    for setting in settings {
        let whole = person.find(setting).y;
        for end in setting.char_indices().map(|(at, _)| &setting[at..]).skip(1) {
            // Its end can also be in an earlier one.
            if settings
                .iter()
                .all(|own| *own == setting || !own.contains(end))
            {
                assert_eq!(person.find(end).y, whole, "{setting} is in two lines");
            }
        }
        lines.push(whole);
    }
    lines.dedup();
    assert!(lines.len() > 1, "all fits in one line");
}

/// From a browser test of the original, `plan-card-markdown.spec.ts`.
#[test]
fn paths_in_inline_code_lead_to_files() {
    let paths = [
        "src/app/[id].tsx",
        "src/app/(tabs)/index.tsx",
        "src/a$b.ts",
        ".gitignore",
        "src/index.ts#L10-L20",
    ];
    let own = paths.map(|path| format!("Open `{path}`."));
    let text = format!(
        "{}\n\nCompare 1before/after and `2before/after`. Keep `word.word` plain.",
        own.join("\n\n")
    );
    let mut person = Person::reads(&[""]);
    let view = person.texts[0].clone();
    person.driver.update(|_, cx| {
        let options = Options {
            workspace: Some("/project"),
            ..Options::default()
        };
        view.update(cx, |view, cx| {
            view.set_source(&text, Growth::Complete, options, cx);
        });
    });
    for path in paths {
        person.clicks(path, 1);
    }
    for plain in ["1before/after", "2before/after", "word.word"] {
        person.clicks(plain, 1);
    }
    let followed = person.followed.take().into_iter();
    let urls: Vec<_> = followed.map(|(link, _)| link.url).collect();
    assert_eq!(urls, paths);
}
