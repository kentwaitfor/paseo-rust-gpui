//! The command center, used without a window. The places are the original's.

#[allow(dead_code, reason = "the pictures use the rest")]
mod sample;

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::{Bounds, Entity, Pixels, PlatformInput, ScrollDelta, ScrollEvent, point, px, size};
use paseo_command_center::{Archived, Row, SublistName, Tab};
use paseo_command_center_entries::Paseo;
use paseo_command_center_view::{CenterEvent, CenterView, Waits, names};
use paseo_shortcuts::Platform;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::overlay;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::Preference;
use sample::{App, shows, workspace};

/// These are on more than one row in the original, or are not named here.
const NOT_COMPARED: [&str; 11] = [
    // Theirs has the padding inside.
    "input",
    "workspace-subtitle",
    "workspace-agent",
    "result-timestamp",
    "row-trailing",
    "sublist-chevron",
    "no-project-icon",
    // The place of the ring, which is only there while it turns.
    "file-search-status",
    // As wide as their texts, and the font is another one.
    "tab-",
    "sublist-back",
    "bar-scrim",
];

struct Try {
    driver: Driver,
    app: Entity<App>,
}

impl Try {
    /// Like the look of the original with this name.
    fn like(look: &str) -> Self {
        let mut looks = shows().looks.into_iter();
        let look = looks.find(|own| own.name == look).expect("a look");
        let platform = Platform {
            is_mac: Keyboard::NATIVE == Keyboard::Mac,
            is_desktop: true,
        };
        let mut app = None;
        let mut driver = Driver::open(look.size(), Preference::Auto, |window, cx| {
            app = Some(cx.entity());
            App::new(look.on, platform, window, cx)
        });
        let app = app.expect("it was opened");
        driver.update(|window, cx| app.update(cx, |app, cx| app.look(&look, window, cx)));
        // It is there now.
        driver.wait(Duration::from_millis(300));
        let keys = look.keys();
        if !keys.is_empty() {
            driver.press(&keys);
        }
        Self { driver, app }
    }

    fn center<R>(
        &mut self,
        act: impl FnOnce(
            &mut CenterView<Paseo>,
            &mut gpui::Window,
            &mut gpui::Context<CenterView<Paseo>>,
        ) -> R,
    ) -> R {
        let app = self.app.clone();
        self.driver.update(|window, cx| {
            let center = app.read(cx).center.clone();
            center.update(cx, |center, cx| act(center, window, cx))
        })
    }

    fn is_open(&mut self) -> bool {
        let is_open = self.center(|center, _, _| center.is_open());
        assert_eq!(is_open, self.driver.update(|_, cx| overlay::is_open(cx)));
        assert_eq!(is_open, self.driver.find(&names::PANEL).is_some());
        is_open
    }

    fn tab(&mut self) -> Option<Tab> {
        self.center(|center, _, _| center.tab())
    }

    fn typed(&mut self) -> String {
        self.center(|center, _, _| center.typed().expect("it is open").to_owned())
    }

    /// What the user wanted since the last time, without what comes by itself.
    fn events(&mut self) -> Vec<CenterEvent<Paseo>> {
        let app = self.app.clone();
        let events = self
            .driver
            .update(|_, cx| app.update(cx, |app, _| std::mem::take(&mut app.events)));
        let wants = events.into_iter();
        wants
            .filter(|event| !matches!(event, CenterEvent::WantsMore { .. }))
            .collect()
    }

    fn is_marked(&mut self, name: &Name) -> bool {
        let row = self.driver.heard(name).expect("the row is there");
        row.is_selected
    }
}

/// A row with this workspace.
fn row(id: &str) -> Name {
    Name::of("command-center-workspace", workspace(id))
}

fn action(id: &str) -> Name {
    Name::of("command-center-entry", id)
}

fn unarchive(id: &str) -> Name {
    Name::of("command-center-unarchive", workspace(id))
}

/// What was chosen, in short.
fn taken(events: &[CenterEvent<Paseo>]) -> Vec<String> {
    let short = |event: &CenterEvent<Paseo>| match event {
        CenterEvent::Takes(Row::Workspace(hit)) => format!("open {}", hit.workspace.key.id),
        CenterEvent::Takes(Row::Entry(entry)) => format!("do {}", entry.id),
        CenterEvent::Unarchive(Archived::Workspace(hit)) => {
            format!("unarchive {}", hit.workspace.key.id)
        }
        other => panic!("{other:?}"),
    };
    events.iter().map(short).collect()
}

#[test]
fn it_is_where_the_original_has_it() {
    let measured: BTreeMap<String, BTreeMap<String, [f32; 4]>> =
        serde_json::from_str(include_str!("original-places.json")).expect("a measurement");
    for (look, places) in measured {
        let mut this = Try::like(&look);
        let results = places.get("command-center-results").copied();
        // The app for phones does not name it. It is between the tabs and the end of the screen.
        let [_, top, _, height] = results.unwrap_or([0., 56., 390., 788.]);
        let end = top + height;
        for (id, [x, mut y, mut width, mut height]) in places {
            let short = id.strip_prefix("command-center-").expect("one of these");
            let is_compared = !NOT_COMPARED.iter().any(|name| short.starts_with(name));
            // A list that goes up ends above, and its other rows are out of view there.
            let is_above = results.is_none() && short != "sublist-header" && y + height <= top;
            let is_bar = matches!(short, "scope-bar" | "tabs");
            if !is_compared && short != "input-container" || y >= end || is_above && !is_bar {
                continue;
            }
            let theme = short.strip_prefix("theme-");
            let name = match short {
                "switch-model" => action("agent:switch-model"),
                "change-theme" => action("root:change-theme"),
                _ => match theme {
                    // Theirs have other names, and the order is the same.
                    Some(theme) => action(&format!("root:themes:built-in:{theme}")),
                    None => named(&id),
                },
            };
            let place = this.driver.find(&name);
            let place = place.unwrap_or_else(|| panic!("{look}: no {id}"));
            let mut right = x + width;
            if short.starts_with("workspace-") && height == 34. {
                // This is only what the padding of the row leaves.
                let gap = if look.contains('-') { 12. } else { 6. };
                (y, width) = (y - gap, width + 32.);
                (height, right) = (height + gap * 2., right + 16.);
            }
            // The last one is cut off here, and there only one does not see the rest.
            let height = height.min(end - y);
            let is = [place.top(), place.right(), place.size.height].map(f32::from);
            let was = [y, right, height];
            // The text in the field is higher than theirs, which had another font.
            let is_same = is.iter().zip(was).all(|(is, was)| (is - was).abs() <= 1.);
            assert!(is_same, "{look}: {id} is {is:?} and was {was:?}");
            if !short.starts_with("unarchive") {
                // A browser keeps parts of a pixel, and GPUI puts edges on whole ones.
                assert_eq!(f32::from(place.size.width), width.round(), "{look}: {id}");
            }
        }
    }
}

fn named(id: &str) -> Name {
    let (kind, rest) = id.split_once('-').expect("a longer name");
    Name::of(kind, rest)
}

#[test]
fn the_keys_choose_a_row() {
    let mut this = Try::like("all");
    assert!(this.is_marked(&row("w1")));
    this.driver.press("down down up");
    assert!(this.is_marked(&row("w2")));
    assert!(!this.is_marked(&row("w1")));
    this.driver.press("enter");
    assert!(!this.is_open());
    assert_eq!(taken(&this.events()), ["open w2"]);
}

#[test]
fn a_click_chooses_a_row() {
    let mut this = Try::like("all");
    this.driver.click(&row("w3"));
    assert!(!this.is_open());
    assert_eq!(taken(&this.events()), ["open w3"]);
}

#[test]
fn escape_and_a_click_beside_it_close_it() {
    let mut this = Try::like("found");
    this.driver.press("escape");
    assert!(!this.is_open());
    this.center(|center, window, cx| center.show_tab(Tab::Archived, window, cx));
    assert!(this.is_open());
    assert_eq!(this.typed(), "");
    this.driver.click_at(point(px(20.), px(400.)));
    assert!(!this.is_open());
    assert_eq!(this.events(), []);
}

#[test]
fn tab_goes_through_the_tabs() {
    let mut this = Try::like("found");
    this.driver.press("tab tab");
    assert_eq!(this.tab(), Some(Tab::Archived));
    assert_eq!(this.typed(), "pin");
    assert!(this.is_marked(&row("a2")));
    this.driver.press("shift-tab");
    assert_eq!(this.tab(), Some(Tab::Workspaces));
    this.driver.click(&names::tab(Tab::Actions));
    assert_eq!(this.tab(), Some(Tab::Actions));
    // The field still has the keyboard.
    this.driver.press("backspace");
    assert_eq!(this.typed(), "pi");
}

#[test]
fn a_list_of_its_own_opens_and_goes_back() {
    let mut this = Try::like("themes");
    assert_eq!(this.tab(), None);
    assert_eq!(this.typed(), "");
    this.driver.click(&names::BACK);
    assert_eq!(this.tab(), Some(Tab::All));
    this.driver.press("c h a n g e space t h e m e enter");
    this.driver.press("d a r k enter");
    assert!(!this.is_open());
    assert_eq!(taken(&this.events()), ["do root:themes:built-in:dark"]);
}

#[test]
fn the_keyboard_can_press_the_button_that_goes_back() {
    let mut this = Try::like("themes");
    this.driver.press("tab");
    assert!(this.driver.has_focus(&names::BACK));
    this.driver.press("enter");
    assert_eq!(this.tab(), Some(Tab::All));
    assert_eq!(this.events(), []);
}

#[test]
fn a_list_that_a_key_opened_closes_with_escape() {
    let mut this = Try::like("all");
    this.driver.press("escape");
    let themes = SublistName::Themes;
    this.center(move |center, window, cx| center.show_sublist(themes, window, cx));
    assert!(this.driver.find(&names::SUBLIST).is_some());
    this.driver.press("escape");
    assert!(!this.is_open());
}

#[test]
fn the_button_brings_a_workspace_back_and_does_not_open_it() {
    let mut this = Try::like("archived");
    this.driver.click(&unarchive("a2"));
    assert!(this.is_open());
    assert_eq!(taken(&this.events()), ["unarchive a2"]);

    // Not twice at once.
    let app = this.app.clone();
    this.driver.update(|window, cx| {
        app.update(cx, |app, cx| {
            let id = paseo_command_center::RowId::Workspace(workspace("a2"));
            app.change(|contents| contents.unarchiving = vec![id], window, cx);
        });
    });
    this.driver.click(&unarchive("a2"));
    assert!(this.is_open());
    assert_eq!(this.events(), []);
}

#[test]
fn what_opens_gets_the_keyboard_but_an_action_gives_it_back() {
    let mut this = Try::like("all");
    this.driver.press("escape");
    let focused = |this: &mut Try| this.driver.update(|window, cx| window.focused(cx));
    // Something in the window.
    this.driver.press("tab");
    let before = focused(&mut this);
    assert!(before.is_some());
    this.center(|center, window, cx| center.show_tab(Tab::Actions, window, cx));
    assert_ne!(focused(&mut this), before);
    this.driver.press("h o m e enter");
    assert_eq!(taken(&this.events()), ["do root:home"]);
    assert_eq!(focused(&mut this), before);

    this.center(|center, window, cx| center.show_tab(Tab::Workspaces, window, cx));
    this.driver.press("enter");
    assert_eq!(taken(&this.events()), ["open w1"]);
    assert_ne!(focused(&mut this), before);
}

#[test]
fn it_follows_the_marked_row() {
    let mut this = Try::like("workspaces");
    this.driver.press("up");
    let last = Name::new("command-center-show-all-archived");
    assert!(this.is_marked(&last));
    let list = this.driver.find(&names::RESULTS).expect("the list");
    let place: Bounds<Pixels> = this.driver.find(&last).expect("it is in view");
    assert!(place.bottom() <= list.bottom());
    assert_eq!(this.driver.find(&row("w1")), None);
}

#[test]
fn it_asks_for_more_at_the_end() {
    let mut this = Try::like("workspaces");
    let more = |this: &mut Try| {
        let app = this.app.clone();
        let events = this
            .driver
            .update(|_, cx| app.update(cx, |app, _| std::mem::take(&mut app.events)));
        events.len()
    };
    assert_eq!(more(&mut this), 0);
    this.driver.press("up");
    assert_eq!(more(&mut this), 1);
    this.driver.press("up down");
    assert_eq!(more(&mut this), 0);
}

#[test]
fn it_says_that_the_archive_is_still_searched() {
    let mut this = Try::like("loading");
    assert!(this.driver.find(&names::LOADING).is_some());
    assert_eq!(this.driver.find(&names::EMPTY), None);
    this.driver.press("x");
    assert_eq!(this.driver.find(&names::LOADING), None);
    assert_eq!(this.driver.find(&names::EMPTY), None);
    assert!(this.driver.find(&names::SEARCHING).is_some());
    assert!(this.driver.find(&names::FOOTER).is_some());

    let app = this.app.clone();
    this.driver.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.change(|contents| contents.waits = Waits::default(), window, cx);
        });
    });
    assert_eq!(this.driver.find(&names::SEARCHING), None);
    assert!(this.driver.find(&names::FOOTER).is_none());
}

#[test]
fn a_list_that_waits_says_nothing_about_no_matches() {
    let mut this = Try::like("nothing");
    assert!(this.driver.find(&names::EMPTY).is_some());
    let app = this.app.clone();
    this.driver.update(|window, cx| {
        app.update(cx, |app, cx| {
            let fail = |contents: &mut paseo_command_center_view::Contents<Paseo>| {
                contents.error = Some("the daemon is gone".into());
            };
            app.change(fail, window, cx);
        });
    });
    assert_eq!(this.driver.find(&names::EMPTY), None);
    assert!(this.driver.find(&names::ERROR).is_some());
}

#[test]
fn on_a_phone_the_list_goes_up_from_the_field() {
    let mut this = Try::like("app-workspaces");
    let place = |this: &mut Try, id| this.driver.find(&row(id)).expect("the row");
    let first = place(&mut this, "w1");
    assert!(place(&mut this, "w2").bottom() <= first.top());
    this.driver.press("up");
    assert!(this.is_marked(&row("w2")));
    this.driver.press("down");
    assert!(this.is_marked(&row("w1")));

    // The last row comes into view below the tabs, and the way back leads to the field again.
    this.driver.press("down");
    let last = Name::new("command-center-show-all-archived");
    assert!(this.is_marked(&last));
    let bar = this.driver.find(&names::SCOPE_BAR).expect("the tabs");
    let top = this.driver.find(&last).expect("it is in view").top();
    assert_eq!(top, bar.bottom());
    assert_eq!(this.driver.find(&row("w1")), None);
    this.driver.press("up");
    assert_eq!(place(&mut this, "w1"), first);
}

#[test]
fn on_a_phone_the_list_stays_while_more_comes() {
    let mut this = Try::like("app-workspaces");
    this.driver
        .press("up up up up up up up up up up up up up up");
    let marked = row("w16");
    assert!(this.is_marked(&marked));
    let before = this.driver.find(&marked);
    let app = this.app.clone();
    this.driver.update(|window, cx| {
        app.update(cx, |app, cx| {
            app.change(|contents| contents.latest_archived.truncate(1), window, cx);
        });
    });
    assert_eq!(this.driver.find(&marked), before);
}

#[test]
fn a_finger_scrolls_the_list_of_a_phone() {
    let mut this = Try::like("app-workspaces");
    let before = this.driver.find(&row("w5")).expect("the row");
    let steps = [(0., 20.); 5];
    let every = Duration::from_millis(16);
    this.driver.touch(point(px(200.), px(300.)), &steps, every);
    let after = this.driver.find(&row("w5")).expect("the row");
    assert!(after.top() > before.top() + px(60.), "{before:?} {after:?}");
    this.driver.lift(true);
    assert!(this.is_open());
}

#[test]
fn on_a_phone_buttons_empty_the_field_and_close_it() {
    let mut this = Try::like("app-found");
    this.driver.click(&names::CLEAR);
    assert_eq!(this.typed(), "");
    assert_eq!(this.driver.find(&names::CLEAR), None);
    this.driver.press("x");
    assert_eq!(this.typed(), "x");
    // Also above the pill that one sees.
    let tab = names::tab(Tab::Actions);
    let place = this.driver.find(&tab).expect("the tab");
    this.driver
        .click_at(point(place.center().x, place.top() + px(2.)));
    assert_eq!(this.tab(), Some(Tab::Actions));
    this.driver.click(&names::CLOSE);
    assert!(!this.is_open());
    assert_eq!(this.events(), []);
}

#[test]
fn the_open_tab_comes_into_view() {
    let mut this = Try::like("app-all");
    this.driver.resize(size(px(200.), px(844.)));
    let tab = names::tab(Tab::Actions);
    let right = |this: &mut Try| this.driver.find(&tab).expect("the tab").right();
    assert!(right(&mut this) > px(200.));
    this.driver.press("shift-tab");
    this.driver.wait(Duration::from_millis(50));
    assert_eq!(this.tab(), Some(Tab::Actions));
    assert_eq!(right(&mut this).round(), px(184.));
}

fn wheel(this: &mut Try, down: f32) {
    let position = this
        .driver
        .find(&names::RESULTS)
        .expect("the list")
        .center();
    this.driver.move_mouse(position);
    let event = PlatformInput::Scroll(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-down))),
        ..ScrollEvent::default()
    });
    this.driver.update(|window, cx| {
        window.dispatch_event(event, cx);
    });
}

#[test]
fn a_list_that_was_scrolled_stays_while_its_rows_change() {
    let mut this = Try::like("workspaces");
    wheel(&mut this, 200.);
    let some = row("w7");
    let place = this.driver.find(&some).expect("it is in view");
    let app = this.app.clone();
    this.driver.update(|window, cx| {
        app.update(cx, |app, cx| {
            let rename = |contents: &mut paseo_command_center_view::Contents<Paseo>| {
                let first = std::rc::Rc::make_mut(&mut contents.workspaces[0]);
                first.title = "renamed".into();
            };
            app.change(rename, window, cx);
        });
    });
    assert_eq!(this.driver.find(&some), Some(place));
    // The keys go on from the marked row, and it comes into view.
    this.driver.press("down");
    assert!(this.is_marked(&row("w2")));
    assert!(
        this.driver
            .find(&some)
            .is_none_or(|now| now.top() > place.top())
    );
}

#[test]
fn typing_marks_the_first_row_again_and_goes_up_to_it() {
    let mut this = Try::like("workspaces");
    this.driver.press("down down down");
    wheel(&mut this, 200.);
    this.driver.press("e");
    let app = this.app.clone();
    let first = this.driver.update(|_, cx| {
        let center = app.read(cx).center.read(cx);
        center.typed().map(str::to_owned)
    });
    assert_eq!(first.as_deref(), Some("e"));
    let list = this.driver.find(&names::RESULTS).expect("the list");
    let marked = (1..20).map(|at| row(&format!("w{at}"))).filter(|name| {
        let heard = this.driver.heard(name);
        heard.is_some_and(|heard| heard.is_selected)
    });
    let marked: Vec<_> = marked.collect();
    assert_eq!(marked.len(), 1);
    let place = this.driver.find(&marked[0]).expect("it is in view");
    assert!(place.top() - list.top() < px(60.), "it is the first");
}
