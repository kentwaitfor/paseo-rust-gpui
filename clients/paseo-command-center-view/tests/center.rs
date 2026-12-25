//! The command center, used without a window. The places are the original's.

#[allow(dead_code, reason = "the pictures use the rest")]
mod sample;

use std::collections::BTreeMap;
use std::time::Duration;

use gpui::{Bounds, Entity, Pixels, point, px, size};
use paseo_command_center::{Archived, Row, SublistName, Tab};
use paseo_command_center_view::{CenterEvent, CenterView, Waits, names};
use paseo_shortcuts::Platform;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::overlay;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::theme::Preference;
use sample::{App, Made, shows, workspace};

/// These are on more than one row in the original, or are not named here.
const NOT_COMPARED: [&str; 10] = [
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
        let area = size(px(1200.), px(800.));
        let mut driver = Driver::open(area, Preference::Auto, |window, cx| {
            app = Some(cx.entity());
            App::new(platform, window, cx)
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
            &mut CenterView<Made>,
            &mut gpui::Window,
            &mut gpui::Context<CenterView<Made>>,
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
    fn events(&mut self) -> Vec<CenterEvent<Made>> {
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
fn taken(events: &[CenterEvent<Made>]) -> Vec<String> {
    let short = |event: &CenterEvent<Made>| match event {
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
        let end = places["command-center-results"];
        let end = end[1] + end[3];
        for (id, [x, mut y, mut width, mut height]) in places {
            let short = id.strip_prefix("command-center-").expect("one of these");
            if NOT_COMPARED.iter().any(|name| short.starts_with(name)) || y >= end {
                continue;
            }
            let theme = short.strip_prefix("theme-");
            let name = match short {
                "switch-model" | "change-theme" => action(short),
                _ => match theme {
                    // Theirs have other names, and the order is the same.
                    Some(theme) => action(&format!("themes:built-in:{}", theme_name(theme))),
                    None => named(&id),
                },
            };
            let place = this.driver.find(&name);
            let place = place.unwrap_or_else(|| panic!("{look}: no {id}"));
            let mut right = x + width;
            if short.starts_with("workspace-") && height == 34. {
                // This is only what the padding of the row leaves.
                (y, width, height, right) = (y - 6., width + 32., height + 12., right + 16.);
            }
            // The last one is cut off here, and there only one does not see the rest.
            let height = height.min(end - y);
            let is = [place.top(), place.right(), place.size.height].map(f32::from);
            let was = [y, right, height];
            // The text in the field is higher than theirs, which had another font.
            let is_same = is.iter().zip(was).all(|(is, was)| (is - was).abs() <= 1.);
            assert!(is_same, "{look}: {id} is {is:?} and was {was:?}");
            if !short.starts_with("unarchive") {
                assert_eq!(f32::from(place.size.width), width, "{look}: {id}");
            }
        }
    }
}

fn named(id: &str) -> Name {
    let (kind, rest) = id.split_once('-').expect("a longer name");
    Name::of(kind, rest)
}

fn theme_name(id: &str) -> String {
    match id {
        "auto" => "System".into(),
        "pureBlack" => "Pure black".into(),
        other => other[..1].to_uppercase() + &other[1..],
    }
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
    assert_eq!(taken(&this.events()), ["do themes:built-in:Dark"]);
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
    assert_eq!(taken(&this.events()), ["do home"]);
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
            let fail = |contents: &mut paseo_command_center_view::Contents<Made>| {
                contents.error = Some("the daemon is gone".into());
            };
            app.change(fail, window, cx);
        });
    });
    assert_eq!(this.driver.find(&names::EMPTY), None);
    assert!(this.driver.find(&names::ERROR).is_some());
}
