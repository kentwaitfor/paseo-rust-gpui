//! The parts of a page of settings, used without a window.

use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Window, div, point, px, size};
use paseo_ui::card::{Choice, Density, Detail, choice_row, detail_row, rows};
use paseo_ui::control::Press;
use paseo_ui::driver::Driver;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::slider::{Slider, Stop};
use paseo_ui::theme::{ActiveTheme, Preference};

const LEVEL: Name = Name::new("level");
const THUMB: Name = Name::new("level-thumb");
const DETAIL: Name = Name::new("detail");
const PLAIN: Name = Name::new("plain");
const DEAD: Name = Name::new("dead");
const PREVIEW: Name = Name::new("preview");

fn stop(at: usize) -> Name {
    Name::of("level", at)
}

fn choice(at: usize) -> Name {
    Name::of("choice", at)
}

/// Remembers what was done with it.
#[derive(Default)]
struct Sample {
    level: Option<usize>,
    choice: usize,
    opened: usize,
    taken: Vec<usize>,
    is_busy: bool,
}

impl Render for Sample {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stops = ["Low", "Medium", "High", "Max", "Ultra"];
        let stops = stops.iter().enumerate().map(|(at, label)| Stop {
            name: stop(at),
            label: (*label).into(),
        });
        let slider = Slider::new(LEVEL, stops.collect(), self.level, window, cx);
        let preview = slider
            .dragged_to(cx)
            .map(|at| div().w(px(1.)).h(px(at as f32 + 1.)).named(PREVIEW));
        let sample = cx.entity();
        let take = (!self.is_busy).then(|| -> paseo_ui::slider::Take {
            Rc::new(move |at, _, cx| {
                sample.update(cx, |this, cx| {
                    this.level = Some(at);
                    this.taken.push(at);
                    cx.notify();
                });
            })
        });
        let slider = slider.draw("Thinking", take, window, cx);
        let open: Press = Box::new(cx.listener(|this, _, _, _| this.opened += 1));
        let theme = cx.theme();
        let detail = |hint: Option<&'static str>| Detail {
            label: "Model".into(),
            hint: hint.map(Into::into),
            summary: Some("Sonnet".into()),
            ..Detail::default()
        };
        let details = [
            detail_row(
                DETAIL,
                detail(None),
                Some(open),
                Density::Sheet,
                theme,
                window,
            ),
            detail_row(DEAD, detail(None), None, Density::Sheet, theme, window),
            detail_row(
                PLAIN,
                detail(Some("What answers")),
                Some(Box::new(|_, _, _| {})),
                Density::Page(Sizing::Pointer),
                theme,
                window,
            ),
        ];
        let choices = (0..2).map(|at| {
            let choose: Press = Box::new(cx.listener(move |this, _, _, cx| {
                this.choice = at;
                cx.notify();
            }));
            let what = Choice {
                label: format!("Choice {at}").into(),
                hint: (at == 1).then(|| "With a hint".into()),
                is_chosen: self.choice == at,
                ..Choice::default()
            };
            choice_row(
                choice(at),
                what,
                (!self.is_busy).then_some(choose),
                theme,
                window,
            )
        });
        div()
            .w(px(358.))
            .child(slider)
            .child(rows(details, theme))
            .child(rows(choices, theme))
            .children(preview)
    }
}

struct Try {
    driver: Driver,
    sample: gpui::Entity<Sample>,
}

impl Try {
    fn open(sample: Sample) -> Self {
        let mut view = None;
        let driver = Driver::open(size(px(390.), px(844.)), Preference::Auto, |_, cx| {
            view = Some(cx.entity());
            sample
        });
        let sample = view.unwrap();
        Self { driver, sample }
    }

    fn see<R>(&mut self, look: impl FnOnce(&Sample) -> R) -> R {
        let sample = self.sample.clone();
        self.driver.update(|_, cx| look(sample.read(cx)))
    }

    /// The middle of the thumb.
    fn thumb(&mut self) -> f32 {
        self.driver.find(&THUMB).unwrap().center().x.into()
    }

    fn preview(&mut self) -> Option<f32> {
        let mark = self.driver.find(&PREVIEW)?;
        Some(f32::from(mark.size.height) - 1.)
    }
}

#[test]
fn a_press_takes_a_place() {
    let mut own = Try::open(Sample::default());
    assert!((own.thumb() - 14.).abs() < 0.1, "nothing is chosen yet");
    own.driver.click(&stop(3));
    assert_eq!(own.see(|own| own.taken.clone()), [3]);
    assert!((own.thumb() - (14. + 330. * 0.75)).abs() < 0.1);
    own.driver.click(&stop(3));
    assert_eq!(own.see(|own| own.taken.len()), 1, "it is chosen already");
    let track = own.driver.find(&LEVEL).unwrap();
    assert_eq!(track.size.width, px(358.));
}

#[test]
fn a_drag_shows_a_place_and_takes_it_at_the_end() {
    let mut own = Try::open(Sample::default());
    own.driver.drag(&stop(1), 5);
    assert_eq!(own.see(|own| own.taken.clone()), [1], "that is a press");
    // From the middle at 107 to 257, where the place at 261 is the nearest.
    own.driver.drag(&stop(1), 150);
    assert_eq!(own.see(|own| own.taken.clone()), [1, 3]);
    // Back to where it was, on the same place all the time: no press either.
    own.driver.drag(&stop(3), 20);
    assert_eq!(own.see(|own| own.taken.clone()), [1, 3]);
    own.driver.drag_down(&stop(0), 30);
    assert_eq!(own.see(|own| own.taken.clone()), [1, 3]);
    own.driver.click(&stop(0));
    assert_eq!(own.see(|own| own.taken.clone()), [1, 3, 0]);
}

#[test]
fn a_finger_moves_it_as_well() {
    let mut own = Try::open(Sample::default());
    let every = Duration::from_millis(16);
    let from = point(px(20.), px(18.));
    own.driver
        .touch(from, &[(30., 0.), (60., 2.), (70., 0.)], every);
    // The thumb is there before it is taken.
    assert_eq!(own.preview(), Some(2.));
    assert!((own.thumb() - 179.).abs() < 0.1);
    assert!(own.see(|own| own.taken.is_empty()));
    own.driver.lift(false);
    assert_eq!(own.see(|own| own.taken.clone()), [2]);
    assert_eq!(own.preview(), None);

    own.driver.touch(from, &[(30., 0.), (200., 0.)], every);
    own.driver.lift(true);
    assert_eq!(own.see(|own| own.taken.clone()), [2], "the system took it");
    own.driver.touch(from, &[(0., 30.), (100., 0.)], every);
    // It rests, so that nothing goes on scrolling.
    own.driver.wait(Duration::from_secs(1));
    own.driver.lift(false);
    assert_eq!(own.see(|own| own.taken.clone()), [2], "that scrolls");
}

#[test]
fn a_finger_presses_it() {
    let mut own = Try::open(Sample::default());
    let place = own.driver.find(&stop(3)).unwrap().center();
    own.driver.touch(place, &[(2., 1.)], Duration::ZERO);
    own.driver.lift(false);
    assert_eq!(own.see(|own| own.taken.clone()), [3]);
}

#[test]
fn what_is_busy_stays_as_it_is() {
    let mut own = Try::open(Sample {
        is_busy: true,
        ..Sample::default()
    });
    own.driver.click(&stop(3));
    own.driver.drag(&stop(1), 150);
    own.driver.click(&choice(1));
    assert!(own.see(|own| own.taken.is_empty() && own.choice == 0));
}

#[test]
fn a_row_opens_something_or_takes_a_choice() {
    let mut own = Try::open(Sample::default());
    own.driver.click(&DETAIL);
    own.driver.click(&DEAD);
    assert_eq!(own.see(|own| own.opened), 1);
    own.driver.click(&choice(1));
    assert_eq!(own.see(|own| own.choice), 1);
    let heard = own.driver.heard(&DETAIL).unwrap();
    assert_eq!(heard.label.as_deref(), Some("Model, Sonnet"));
    assert_eq!(own.driver.heard(&choice(1)).unwrap().role, "RadioButton");
    // Rows of a sheet are as tall as a finger needs, and taller ones hold a hint.
    let mut height = |name: &Name| f32::from(own.driver.find(name).unwrap().size.height);
    assert_eq!([height(&DETAIL), height(&choice(0))], [44., 44.]);
    assert_eq!([height(&choice(1)), height(&PLAIN)], [52., 68.]);
}
