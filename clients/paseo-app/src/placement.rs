//! Where the window was, and how large. The next one opens there again.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, DisplayId, Pixels, Point, Size, Task, Window, WindowBounds, point, px,
};
use paseo_ui::shell::Shell;
use paseo_ui::storage::Storage;
use serde_json::{Value, json};

/// The name and the form of Paseo's file. Only `display` is the port's own.
const NAME: &str = "window-state";

const USUAL: Size<f64> = Size {
    width: 1200.,
    height: 800.,
};
const LEAST: Size<f64> = Size {
    width: 400.,
    height: 300.,
};
/// So far from another window, a new one opens.
const STEP: Pixels = px(25.);
/// So much of the window has to be on the screen. Otherwise nobody could reach it.
const REACHABLE: Size<f64> = Size {
    width: 100.,
    height: 80.,
};
/// A window that is moved or resized tells it many times.
const SETTLED: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, PartialEq)]
struct Placement {
    spot: Option<Spot>,
    size: Size<f64>,
    is_maximized: bool,
}

/// Paseo counts from the main screen. GPUI counts from the corner of the window's own one, so that
/// one is kept too.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    x: f64,
    y: f64,
    display: Option<String>,
}

/// A screen, and what the menu bar and the Dock leave of it.
#[derive(Debug, Clone, PartialEq)]
struct Screen {
    display: Option<String>,
    room: Bounds<f64>,
}

impl Placement {
    fn read(text: &str) -> Option<Self> {
        let all: Value = serde_json::from_str(text).ok()?;
        let state = all.get("state")?;
        // Rounded as JavaScript does it.
        let number = |name| Some((state.get(name)?.as_f64()? + 0.5).floor());
        let size = Size {
            width: number("width")?.max(LEAST.width),
            height: number("height")?.max(LEAST.height),
        };
        let display = state.get("display").and_then(Value::as_str);
        let spot = number("x").zip(number("y")).map(|(x, y)| Spot {
            x,
            y,
            display: display.map(Into::into),
        });
        Some(Self {
            spot,
            size,
            is_maximized: state.get("isMaximized") == Some(&Value::Bool(true)),
        })
    }

    fn to_text(&self) -> String {
        let mut state = json!({
            "width": self.size.width as i64,
            "height": self.size.height as i64,
            "isMaximized": self.is_maximized,
        });
        if let Some(spot) = &self.spot {
            state["x"] = json!(spot.x as i64);
            state["y"] = json!(spot.y as i64);
            if let Some(display) = &spot.display {
                state["display"] = json!(display);
            }
        }
        json!({ "version": 1, "state": state }).to_string()
    }

    /// Moves it to where it can be seen on the screens that there are now. The first one is the
    /// main one.
    fn fit(mut self, screens: &[Screen]) -> Self {
        let Some(main) = screens.first() else {
            self.spot = None;
            return self;
        };
        let own = self.spot.as_ref().and_then(|spot| {
            let screen = screens.iter().find(|one| one.display == spot.display)?;
            is_reachable(spot, self.size, screen.room).then_some(screen)
        });
        let room = own.unwrap_or(main).room;
        self.size = Size {
            width: self.size.width.max(LEAST.width).min(room.size.width),
            height: self.size.height.max(LEAST.height).min(room.size.height),
        };
        self.spot = self.spot.filter(|_| own.is_some()).map(|spot| Spot {
            x: within(spot.x, room.origin.x, room.size.width - self.size.width),
            y: within(spot.y, room.origin.y, room.size.height - self.size.height),
            ..spot
        });
        self
    }
}

fn within(place: f64, start: f64, free: f64) -> f64 {
    place.max(start).min(start + free)
}

fn is_reachable(spot: &Spot, size: Size<f64>, room: Bounds<f64>) -> bool {
    let seen = |place: f64, length: f64, start: f64, room: f64| {
        (place + length).min(start + room) - place.max(start)
    };
    let width = seen(spot.x, size.width, room.origin.x, room.size.width);
    let height = seen(spot.y, size.height, room.origin.y, room.size.height);
    width >= REACHABLE.width.min(size.width) && height >= REACHABLE.height.min(size.height)
}

/// Where the next window opens.
pub(crate) fn find(storage: &dyn Storage, cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let kept = storage.read(NAME).and_then(|text| Placement::read(&text));
    let displays = displays(cx);
    let screens: Vec<_> = displays.iter().map(|(_, screen)| screen.clone()).collect();
    let Some(place) = kept.map(|kept| kept.fit(&screens)) else {
        return (WindowBounds::centered(None, pixels(USUAL), cx), None);
    };
    let (bounds, display) = match &place.spot {
        Some(spot) => {
            let origin = point(px(spot.x as f32), px(spot.y as f32));
            let own = displays
                .iter()
                .find(|(_, screen)| screen.display == spot.display);
            let bounds = Bounds::new(origin, pixels(place.size));
            (bounds, own.map(|(id, _)| *id))
        }
        None => (Bounds::centered(None, pixels(place.size), cx), None),
    };
    let bounds = if place.is_maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    (bounds, display)
}

fn pixels(size: Size<f64>) -> Size<Pixels> {
    size.map(|length| px(length as f32))
}

/// The main one comes first.
fn displays(cx: &App) -> Vec<(DisplayId, Screen)> {
    let main = cx.primary_display().map(|display| display.id());
    let mut all: Vec<_> = cx
        .displays()
        .into_iter()
        .map(|display| {
            let screen = Screen {
                display: display.uuid().ok().map(|id| id.to_string()),
                room: display.visible_bounds().map(|length| length.to_f64()),
            };
            (display.id(), screen)
        })
        .collect();
    all.sort_by_key(|(id, _)| Some(*id) != main);
    all
}

/// Where another window opens: a little below the one in front, so that both can be seen.
pub(crate) fn beside(cx: &mut App) -> (WindowBounds, Option<DisplayId>) {
    let front = cx.active_window().and_then(|front| {
        let place = front.update(cx, |_, window, cx| {
            let bounds = window.window_bounds().get_bounds();
            Some((bounds.origin, window.display(cx)?))
        });
        place.ok().flatten()
    });
    let Some((origin, display)) = front else {
        return (WindowBounds::centered(None, pixels(USUAL), cx), None);
    };
    let bounds = next_to(origin, display.visible_bounds());
    (WindowBounds::Windowed(bounds), Some(display.id()))
}

/// Starts again at the edge of the screen where there is no more room.
fn next_to(front: Point<Pixels>, screen: Bounds<Pixels>) -> Bounds<Pixels> {
    let size = pixels(USUAL);
    let along = |front: Pixels, start: Pixels, room: Pixels, needed: Pixels| {
        let next = front + STEP;
        if next + needed <= start + room {
            next
        } else {
            start
        }
    };
    let origin = point(
        along(front.x, screen.origin.x, screen.size.width, size.width),
        along(front.y, screen.origin.y, screen.size.height, size.height),
    );
    Bounds::new(origin, size)
}

/// Keeps where the window is, until it closes or the app quits.
pub(crate) fn follow(storage: Rc<dyn Storage>, window: &mut Window, cx: &mut Context<Shell>) {
    let bounds = window.window_bounds().get_bounds();
    let last = Rc::new(Last {
        // A maximized window goes back to this one.
        place: RefCell::new(place(bounds, window.is_maximized(), window, cx)),
        written: RefCell::default(),
        storage,
        is_over: Cell::new(false),
    });
    let waiting: Cell<Option<Task<()>>> = Cell::default();
    let own = last.clone();
    cx.observe_window_bounds(window, move |_, window, cx| {
        let own = own.clone();
        // It replaces the one before, which then ends.
        waiting.set(Some(cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(SETTLED).await;
            // The window may be closed by now.
            let _ = cx.update(|window, cx| own.keep(window, cx));
        })));
    })
    .detach();
    let own = last.clone();
    window.on_window_should_close(cx, move |window, cx| {
        own.keep(window, cx);
        own.is_over.set(true);
        true
    });
    let handle = window.window_handle();
    cx.on_app_quit(move |_, cx| {
        let _ = handle.update(cx, |_, window, cx| last.keep(window, cx));
        async {}
    })
    .detach();
}

struct Last {
    place: RefCell<Placement>,
    written: RefCell<String>,
    storage: Rc<dyn Storage>,
    /// While it closes, a window may tell things that nobody wants to see again.
    is_over: Cell<bool>,
}

impl Last {
    fn keep(&self, window: &Window, cx: &App) {
        // As in Paseo, a full screen is not opened again.
        if self.is_over.get() || window.is_fullscreen() {
            return;
        }
        if window.is_maximized() {
            self.place.borrow_mut().is_maximized = true;
        } else {
            let bounds = window.window_bounds().get_bounds();
            self.place.replace(place(bounds, false, window, cx));
        }
        let text = self.place.borrow().to_text();
        if self.written.replace(text.clone()) != text {
            self.storage.write(NAME, &text);
        }
    }
}

fn place(bounds: Bounds<Pixels>, is_maximized: bool, window: &Window, cx: &App) -> Placement {
    let whole = |length: Pixels| length.to_f64().round();
    let display = window.display(cx);
    Placement {
        spot: Some(Spot {
            x: whole(bounds.origin.x),
            y: whole(bounds.origin.y),
            display: display.and_then(|display| Some(display.uuid().ok()?.to_string())),
        }),
        size: bounds.size.map(whole),
        is_maximized,
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, size};
    use paseo_ui::device::Device;
    use paseo_ui::shell;
    use paseo_ui::theme::Preference;

    use super::*;

    fn screen(display: &str, room: [f64; 4]) -> Screen {
        let [x, y, width, height] = room;
        Screen {
            display: Some(display.into()),
            room: Bounds::new(point(x, y), size(width, height)),
        }
    }

    fn placed(display: &str, room: [f64; 4]) -> Placement {
        let [x, y, width, height] = room;
        Placement {
            spot: Some(Spot {
                x,
                y,
                display: Some(display.into()),
            }),
            size: size(width, height),
            is_maximized: false,
        }
    }

    const FULL: [f64; 4] = [0., 0., 1920., 1080.];

    #[test]
    fn a_place_comes_back_from_its_text() {
        let mut place = placed("main", [100., -20., 1000., 700.]);
        assert_eq!(Placement::read(&place.to_text()), Some(place.clone()));
        place.is_maximized = true;
        place.spot = None;
        assert_eq!(Placement::read(&place.to_text()), Some(place));
    }

    #[test]
    fn a_broken_text_is_read_as_far_as_paseo_does() {
        let read = |state: &str| Placement::read(&format!(r#"{{"version":1,"state":{state}}}"#));
        assert_eq!(Placement::read("{ not valid json"), None);
        assert_eq!(read(r#"{"isMaximized":true}"#), None);
        let small = read(r#"{"width":100,"height":50}"#).expect("a size");
        assert_eq!(small.size, LEAST);
        let half = read(r#"{"x":"nope","y":3,"width":1000.5,"height":700}"#).expect("a size");
        assert_eq!((half.spot, half.size), (None, size(1001., 700.)));
    }

    #[test]
    fn a_window_that_can_be_seen_stays_where_it_was() {
        let screens = [screen("main", FULL), screen("other", FULL)];
        for place in [
            placed("main", [100., 100., 1000., 700.]),
            placed("other", [0., 380., 1000., 700.]),
        ] {
            assert_eq!(place.clone().fit(&screens), place);
        }
    }

    #[test]
    fn a_window_out_of_reach_only_keeps_its_size() {
        let place = placed("main", [5000., 5000., 1000., 700.]);
        let fitted = place.clone().fit(&[screen("main", FULL)]);
        assert_eq!((fitted.spot, fitted.size), (None, place.size));
        // Its screen is gone.
        let place = placed("other", [100., 100., 1000., 700.]);
        let fitted = place.clone().fit(&[screen("main", FULL)]);
        assert_eq!((fitted.spot, fitted.size), (None, place.size));
        assert_eq!(place.fit(&[]).spot, None);
    }

    #[test]
    fn a_window_that_is_too_large_or_half_outside_moves_in() {
        let screens = [screen("main", [0., 25., 1920., 1055.])];
        for (from, to) in [
            ([1820., 0., 3000., 2000.], [0., 25., 1920., 1055.]),
            ([1500., 900., 1000., 700.], [920., 380., 1000., 700.]),
            ([-300., 100., 1000., 700.], [0., 100., 1000., 700.]),
        ] {
            assert_eq!(placed("main", from).fit(&screens), placed("main", to));
        }
    }

    #[test]
    fn the_next_window_is_as_large_as_the_last_one() {
        let app = TestAppContext::single();
        let device = Device::forgetful();
        let storage = device.storage.clone();
        app.update(|cx| shell::init(Preference::Auto, device, cx));
        let open = |app: &TestAppContext| app.update(|cx| find(&*storage, cx).0.get_bounds().size);
        assert_eq!(open(&app), pixels(USUAL));

        let mut app = app;
        let kept = storage.clone();
        let window = app.add_window(|window, cx| {
            follow(kept, window, cx);
            Shell::new(window, cx)
        });
        app.simulate_window_resize(window.into(), size(px(900.), px(600.)));
        app.executor().advance_clock(SETTLED / 2);
        assert_eq!(storage.read(NAME), None, "it may still change");
        app.executor().advance_clock(SETTLED);
        app.run_until_parked();
        assert_eq!(open(&app), size(px(900.), px(600.)));
    }
    #[test]
    fn another_window_opens_where_both_can_be_seen() {
        let at = |x: f32, y: f32| point(px(x), px(y));
        let screen = Bounds::new(at(0., 30.), size(px(1500.), px(900.)));
        let opened = |front| next_to(front, screen);
        assert_eq!(opened(at(100., 40.)).size, pixels(USUAL));
        assert_eq!(opened(at(100., 40.)).origin, at(125., 65.));
        assert_eq!(opened(at(290., 40.)).origin, at(0., 65.));
        assert_eq!(opened(at(290., 120.)).origin, at(0., 30.));
    }
}
