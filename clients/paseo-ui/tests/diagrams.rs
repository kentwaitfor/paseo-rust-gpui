//! Diagrams in a text, looked at as a person would. Something small stands in for what draws them.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Entity, Modifiers, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollEvent, Size, Subscription, Task, Window, div, point, px, size,
};
use paseo_content::markdown::prepare::{Growth, Options};
use paseo_ui::content::{
    Choices, Density, Enlarged, Markdown, Picture, Place, Reshaped, Selection, selectable,
};
use paseo_ui::device::PhoneApp;
use paseo_ui::diagrams::{Draws, Wanted, draw_with};
use paseo_ui::driver::Driver;
use paseo_ui::lightbox::Lightbox;
use paseo_ui::names::{self, Name};
use paseo_ui::theme::{Preference, ThemeName};

const WIDTH: f32 = 600.;
const WINDOW: Size<Pixels> = size(px(1000.), px(800.));
const COPY: &str = if cfg!(target_os = "macos") {
    "cmd-c"
} else {
    "ctrl-c"
};

/// A source says only how large its diagram is, as in `300x200`.
fn diagram(size: &str) -> String {
    format!("Before\n\n```mermaid\n{size}\n```\n\nAfter")
}

#[derive(Clone, Default)]
struct Artist(Rc<RefCell<Vec<Wanted>>>);

impl Draws for Artist {
    fn draw(&self, wanted: Wanted, _: &App) -> Task<Option<String>> {
        let last = wanted.source.lines().last();
        let size = last.and_then(|line| line.split_once('x'));
        let size = size.and_then(|(width, height)| {
            Some((width.parse::<f32>().ok()?, height.parse::<f32>().ok()?))
        });
        self.0.borrow_mut().push(wanted);
        Task::ready(size.map(|(width, height)| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}"><rect width="100%" height="100%" fill="#f00"/></svg>"##
            )
        }))
    }
}

struct Page {
    selection: Entity<Selection>,
    text: Entity<Markdown>,
    lightbox: Entity<Lightbox>,
    /// How often the text got another height by itself.
    reshaped: usize,
    _heard: [Subscription; 2],
}

impl Page {
    fn new(text: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let selection = cx.new(Selection::new);
        let choices = Choices {
            ui: "Sans".into(),
            mono: "Mono".into(),
            syntax: paseo_highlight::Theme::One,
        };
        let text = Markdown::new(text, Options::default(), choices, Density::default());
        let text = cx.new(|cx| text.selected_in(&selection, Place::default(), cx));
        let heard = [
            cx.subscribe_in(&text, window, |page, _, Enlarged(picture), window, cx| {
                page.lightbox.update(cx, |lightbox, cx| {
                    lightbox.open(Picture::Ready(picture.clone()), window, cx)
                });
            }),
            cx.subscribe(&text, |page, _, _: &Reshaped, _| page.reshaped += 1),
        ];
        Self {
            selection,
            text,
            lightbox: cx.new(|cx| Lightbox::new(cx)),
            reshaped: 0,
            _heard: heard,
        }
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = div().w(px(WIDTH)).child(self.text.clone());
        let text = div()
            .id("page")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(
                div()
                    .flex_none()
                    .child(selectable(&self.selection, text, cx)),
            );
        div().size_full().child(text).child(self.lightbox.clone())
    }
}

struct Person {
    driver: Driver,
    page: Entity<Page>,
    artist: Artist,
}

impl Person {
    fn reads(text: &str) -> Self {
        Self::reads_in(text, PhoneApp(false))
    }

    fn reads_in(text: &str, app: PhoneApp) -> Self {
        let artist = Artist::default();
        let (draws, text) = (artist.clone(), text.to_owned());
        let mut made = None;
        let mut driver = Driver::open(WINDOW, Preference::Always(ThemeName::Dark), |window, cx| {
            cx.set_global(app);
            draw_with(draws, cx);
            made = Some(cx.entity());
            Page::new(&text, window, cx)
        });
        driver.move_mouse(point(px(900.), px(700.)));
        Self {
            driver,
            page: made.expect("it was made"),
            artist,
        }
    }

    fn gets_text(&mut self, source: &str, growth: Growth) {
        let page = self.page.clone();
        self.driver.update(|_, cx| {
            let text = page.read(cx).text.clone();
            text.update(cx, |text, cx| {
                text.set_source(source, growth, Options::default(), cx);
            });
        });
    }

    fn sees_diagram(&mut self) -> Option<Bounds<Pixels>> {
        self.driver.find(&names::MERMAID_PICTURE)
    }

    fn reshaped(&mut self) -> usize {
        let page = self.page.clone();
        self.driver.update(|_, cx| page.read(cx).reshaped)
    }

    fn turns_wheel(&mut self, at: Point<Pixels>, modifiers: Modifiers) {
        self.driver.update(|window, cx| {
            let event = ScrollEvent {
                position: at,
                delta: ScrollDelta::Pixels(point(px(0.), px(100.))),
                modifiers,
                ..ScrollEvent::default()
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        });
    }

    /// How much larger the diagram is than at first.
    fn scale(&mut self) -> f32 {
        let page = self.page.clone();
        let scale = self
            .driver
            .update(|_, cx| page.read(cx).text.read(cx).diagram_scale(0, cx));
        scale.expect("a diagram")
    }

    fn copies(&mut self) -> Option<String> {
        self.driver.press(COPY);
        self.driver.update(|_, cx| cx.read_from_clipboard()?.text())
    }

    fn taps(&mut self, at: Point<Pixels>) {
        self.driver.touch(at, &[], Duration::ZERO);
        self.driver.lift(false);
    }

    fn taps_on(&mut self, name: &Name) {
        let place = self.driver.find(name).expect("nothing has this name");
        self.taps(place.center());
    }

    fn wanted(&self) -> Vec<Wanted> {
        self.artist.0.borrow().clone()
    }
}

#[test]
fn a_diagram_takes_the_place_of_its_source() {
    for (source, height) in [("300x200", 200.), ("300x20", 56.), ("900x2000", 480.)] {
        let mut person = Person::reads(&diagram(source));
        let seen = person.sees_diagram().expect("a diagram");
        assert_eq!(seen.size, size(px(WIDTH), px(height)), "{source}");
        assert_eq!(person.reshaped(), 1);
        let wanted = Wanted {
            source: source.to_owned(),
            is_dark: true,
            page_width: WIDTH,
            thins_dates: true,
        };
        assert_eq!(person.wanted(), [wanted]);
    }
}

#[test]
fn what_cannot_be_drawn_or_is_not_safe_stays_code() {
    let mut person = Person::reads(&diagram("nothing"));
    assert_eq!(person.sees_diagram(), None);
    assert_eq!(person.wanted().len(), 1);
    let unsafe_one = "flowchart TD\nA@{ img: \"https://example.com/x\" }\n300x200";
    let mut person = Person::reads(&diagram(unsafe_one));
    assert_eq!(person.sees_diagram(), None);
    assert_eq!(person.wanted(), []);
}

#[test]
fn the_last_picture_stays_while_the_source_grows() {
    let mut person = Person::reads("");
    let grows = |person: &mut Person, source: &str| {
        person.gets_text(&format!("```mermaid\n{source}"), Growth::Growing);
        person
            .sees_diagram()
            .map(|seen| f32::from(seen.size.height))
    };
    assert_eq!(grows(&mut person, "flowchart"), None);
    assert_eq!(grows(&mut person, "flowchart\n300x200"), Some(200.));
    assert_eq!(grows(&mut person, "flowchart\n300x200\nmore"), Some(200.));
    assert_eq!(
        grows(&mut person, "flowchart\n300x200\nmore\n300x250"),
        Some(250.)
    );
    person.gets_text(
        "```mermaid\nflowchart\n300x200\nmore\n```",
        Growth::Complete,
    );
    assert_eq!(person.sees_diagram(), None);
}

#[test]
fn people_can_go_to_the_source_and_back() {
    let mut person = Person::reads(&diagram("300x200"));
    person.driver.hover(&names::MERMAID_PICTURE);
    person.driver.click(&names::MERMAID_SOURCE);
    assert_eq!(person.sees_diagram(), None);
    let copy = Name::of("block-copy", "0-0-0");
    let block = person.driver.find(&copy).expect("a block of code");
    let back = Name::of("mermaid-view-diagram", "0-0-0");
    let button = person.driver.find(&back).expect("a way back");
    assert_eq!(button.size, size(px(22.), px(22.)));
    assert_eq!(button.right(), px(WIDTH - 8.));
    // Both icons are in the same corner, as in the original.
    assert!(block.intersects(&button));
    person.driver.click(&back);
    assert!(person.sees_diagram().is_some());
    assert_eq!(person.reshaped(), 3);
}

#[test]
fn the_wheel_scrolls_the_page_unless_a_key_is_held() {
    let mut person = Person::reads(&(diagram("300x200") + &"\n\nMore".repeat(60)));
    let seen = person.sees_diagram().expect("a diagram");
    let zoom = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    person.turns_wheel(seen.center(), zoom);
    assert_eq!(person.scale(), 1.25);
    assert_eq!(person.sees_diagram(), Some(seen));
    person.driver.scroll(&names::MERMAID_PICTURE, 40.);
    let moved = person.sees_diagram().expect("a diagram");
    assert_eq!(moved.top(), seen.top() - px(40.));
    assert_eq!(person.scale(), 1.25);
}

#[test]
fn a_picture_can_be_made_smaller_and_larger() {
    let mut person = Person::reads(&diagram("300x200"));
    let smaller = Name::new("zoom-out");
    person.driver.click(&smaller);
    assert_eq!(person.scale(), 0.8);
    for _ in 0..10 {
        person.driver.click(&smaller);
    }
    assert_eq!(person.scale(), 0.25);
    person.driver.click(&Name::new("zoom-reset"));
    assert_eq!(person.scale(), 1.);
    person.driver.click(&Name::new("zoom-in"));
    assert_eq!(person.scale(), 1.25);
}

#[test]
fn a_selection_around_a_diagram_has_its_source() {
    let mut person = Person::reads(&diagram("300x200"));
    let seen = person.sees_diagram().expect("a diagram");
    // From above the first text to below the last.
    person.driver.update(|window, cx| {
        let left = gpui::MouseButton::Left;
        let down = gpui::MouseDownEvent {
            button: left,
            position: point(px(0.), px(2.)),
            click_count: 1,
            ..gpui::MouseDownEvent::default()
        };
        window.dispatch_event(PlatformInput::MouseDown(down), cx);
        let to = gpui::MouseMoveEvent {
            position: seen.bottom_right() - point(px(1.), px(1.)),
            pressed_button: Some(left),
            ..gpui::MouseMoveEvent::default()
        };
        window.dispatch_event(PlatformInput::MouseMove(to), cx);
    });
    assert_eq!(
        person.copies().as_deref(),
        Some("Before\n\n```mermaid\n300x200\n```")
    );
}

#[test]
fn a_press_on_a_diagram_selects_nothing() {
    let mut person = Person::reads(&diagram("300x200"));
    person.driver.drag_down(&names::MERMAID_PICTURE, 150);
    assert_eq!(person.copies(), None);
}

#[test]
fn a_diagram_can_fill_the_window() {
    let mut person = Person::reads(&diagram("300x200"));
    let enlarge = |person: &mut Person| {
        person.driver.click(&names::MERMAID_LARGER);
        person.driver.find(&names::MERMAID_WINDOW)
    };
    let whole = Bounds::new(Point::default(), WINDOW);
    assert_eq!(enlarge(&mut person), Some(whole));
    // It is drawn again for the room that it has there.
    assert_eq!(person.wanted().last().unwrap().page_width, 1000. - 48.);
    // It is 952 by 634, in the middle.
    person.driver.click_at(point(px(500.), px(400.)));
    assert!(person.driver.find(&names::MERMAID_WINDOW).is_some());
    person.driver.click_at(point(px(500.), px(40.)));
    assert_eq!(person.driver.find(&names::MERMAID_WINDOW), None);
    enlarge(&mut person);
    person.driver.press("escape");
    assert_eq!(person.driver.find(&names::MERMAID_WINDOW), None);
    enlarge(&mut person);
    person.driver.click(&names::MERMAID_CLOSE);
    assert_eq!(person.driver.find(&names::MERMAID_WINDOW), None);
}

#[test]
fn the_app_for_phones_opens_a_diagram_with_a_tap() {
    let mut person = Person::reads_in(&diagram("1152x400"), PhoneApp(true));
    // Half as large as it is, with space around it.
    let seen = person.sees_diagram().expect("a diagram");
    assert_eq!(seen.size, size(px(WIDTH), px(200. + 24.)));
    let wanted = person.wanted().remove(0);
    assert_eq!(wanted.page_width, WIDTH - 24.);
    assert!(!wanted.thins_dates);
    assert_eq!(person.driver.find(&names::MERMAID_LARGER), None);
    person.driver.click(&names::MERMAID_PICTURE);
    assert!(person.driver.find(&names::MERMAID_WINDOW).is_some());
    let source = Name::new("mermaid-source");
    assert_eq!(person.driver.find(&source), None);
    person.driver.click(&names::MERMAID_SOURCE);
    assert!(person.driver.find(&source).is_some());
    person.driver.click(&names::MERMAID_SOURCE);
    assert_eq!(person.driver.find(&source), None);
    person.driver.click(&names::MERMAID_CLOSE);
    assert_eq!(person.driver.find(&names::MERMAID_WINDOW), None);
}

#[test]
fn a_finger_opens_each_diagram_of_a_text_and_presses_the_buttons_over_it() {
    let one = "```mermaid\n1152x400\n```";
    let mut person = Person::reads_in(&format!("{one}\n\n{one}"), PhoneApp(true));
    let seen = person.sees_diagram().expect("a diagram");
    // The other one has the same height.
    let next = seen.size.height + px(20.);
    let below = seen.origin.y < seen.size.height;
    let other = point(px(0.), if below { next } else { -next });
    let source = Name::new("mermaid-source");
    for at in [seen.center(), seen.center() + other] {
        person.taps(at);
        assert!(person.driver.find(&names::MERMAID_WINDOW).is_some());
        person.taps_on(&names::MERMAID_SOURCE);
        let covered = person.driver.find(&names::MERMAID_WINDOW);
        assert_eq!(person.driver.find(&source), covered);
        person.taps_on(&names::MERMAID_CLOSE);
        assert_eq!(person.driver.find(&names::MERMAID_WINDOW), None);
    }
}
