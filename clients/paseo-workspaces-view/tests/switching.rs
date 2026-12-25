//! The list for switching between workspaces, used without a window. Places are the original's.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Bounds, Entity, Pixels, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::overlay;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::Preference;
use paseo_workspaces::WorkspaceKey;
use paseo_workspaces::switcher::{DELAY, Direction};
use paseo_workspaces_view::{SwitcherView, names};
use sample::switched::{App, held, offered, workspace};

const RECENT: [&str; 5] = ["w6", "w1", "w4", "w7", "w3"];

struct Try {
    driver: Driver,
    app: Entity<App>,
}

impl Try {
    fn new() -> Self {
        Self::after(Duration::ZERO)
    }

    fn after(since: Duration) -> Self {
        let mut app = None;
        let area = size(px(1200.), px(800.));
        let driver = Driver::open(area, Preference::Auto, |window, cx| {
            app = Some(cx.entity());
            App::new(since, window, cx)
        });
        let app = app.expect("it was opened");
        Self { driver, app }
    }

    fn switcher<R>(
        &mut self,
        act: impl FnOnce(&mut SwitcherView, &mut gpui::Window, &mut gpui::Context<SwitcherView>) -> R,
    ) -> R {
        let app = self.app.clone();
        self.driver.update(|window, cx| {
            let switcher = app.read(cx).switcher.clone();
            switcher.update(cx, |switcher, cx| act(switcher, window, cx))
        })
    }

    /// Presses the keys that keep it open while they are held. The first workspace is open.
    fn cycle(&mut self) -> bool {
        self.switcher(|switcher, window, cx| {
            let current = workspace("w6");
            let offered = || offered(&RECENT);
            let held = Some(held());
            switcher.cycle(Direction::Next, held, Some(&current), offered, window, cx)
        })
    }

    fn show_until_chosen(&mut self) {
        self.switcher(|switcher, window, cx| {
            let current = workspace("w6");
            switcher.show_until_chosen(Some(&current), offered(&RECENT), window, cx);
        });
    }

    fn let_go(&mut self) {
        self.switcher(SwitcherView::let_go);
    }

    fn is_shown(&mut self) -> bool {
        let is_open = self.driver.update(|_, cx| overlay::is_open(cx));
        assert_eq!(is_open, self.driver.find(&names::SWITCHER).is_some());
        is_open
    }

    /// What the user opened since the last time.
    fn opened(&mut self) -> Vec<WorkspaceKey> {
        let app = self.app.clone();
        self.driver
            .update(|_, cx| app.update(cx, |app, _| std::mem::take(&mut app.opened)))
    }

    fn place(&mut self, name: &paseo_ui::names::Name) -> Bounds<Pixels> {
        self.driver.find(name).expect("it is there")
    }
}

#[test]
fn it_is_where_the_original_has_it() {
    let mut this = Try::new();
    this.show_until_chosen();
    let bounds = |x, y, width, height| Bounds {
        origin: point(px(x), px(y)),
        size: size(px(width), px(height)),
    };
    assert_eq!(
        this.place(&names::SWITCHER),
        bounds(340., 187.5, 520., 361.)
    );
    let row = |id| names::switcher_row(&workspace(id));
    assert_eq!(this.place(&row("w6")), bounds(349., 224.5, 502., 54.));
    assert_eq!(this.place(&row("w3")), bounds(349., 448.5, 502., 54.));
    let first_key = names::switcher_key(1);
    assert_eq!(this.place(&first_key), bounds(823., 241.5, 20., 20.));
    let footer = names::SWITCHER_FOOTER;
    assert_eq!(this.place(&footer), bounds(341., 510.5, 518., 37.));
}

#[test]
fn who_lets_go_soon_never_sees_it() {
    let mut this = Try::new();
    assert!(this.cycle());
    this.driver.wait(DELAY - Duration::from_millis(1));
    assert!(!this.is_shown());
    this.let_go();
    assert_eq!(this.opened(), [workspace("w1")]);
    this.driver.wait(DELAY);
    assert!(!this.is_shown());
    // There is nothing left to end.
    this.let_go();
    assert_eq!(this.opened(), []);
}

#[test]
fn it_goes_on_while_the_key_is_held() {
    let mut this = Try::new();
    this.cycle();
    this.driver.wait(DELAY);
    assert!(this.is_shown());
    assert!(this.driver.has_focus(&names::SWITCHER));
    this.cycle();
    this.driver
        .press("alt-down alt-up alt-tab alt-shift-tab alt-down");
    this.let_go();
    assert_eq!(this.opened(), [workspace("w7")]);
    assert!(!this.is_shown());
}

#[test]
fn its_own_keys_choose() {
    let mut this = Try::new();
    for (keys, opened) in [
        ("enter", Some("w1")),
        ("tab tab enter", Some("w7")),
        ("shift-tab shift-tab enter", Some("w3")),
        ("4", Some("w7")),
        ("alt-1", Some("w6")),
        ("escape", None),
        ("6 a escape", None),
    ] {
        this.show_until_chosen();
        // It was not opened by a key that could come up.
        this.let_go();
        assert!(this.is_shown());
        this.driver.press(keys);
        assert!(!this.is_shown(), "{keys}");
        let opened: Vec<_> = opened.into_iter().map(workspace).collect();
        assert_eq!(this.opened(), opened, "{keys}");
    }
}

#[test]
fn the_mouse_chooses_or_leaves() {
    let mut this = Try::new();
    this.show_until_chosen();
    this.driver.click(&names::switcher_row(&workspace("w4")));
    assert_eq!(this.opened(), [workspace("w4")]);
    assert!(!this.is_shown());
    this.show_until_chosen();
    // Beside a row.
    this.driver.click_at(point(px(600.), px(200.)));
    assert!(this.is_shown());
    this.driver.click_at(point(px(600.), px(100.)));
    assert!(!this.is_shown());
    assert_eq!(this.opened(), []);
}

#[test]
fn the_keyboard_goes_back_if_nothing_is_chosen() {
    let mut this = Try::new();
    let before = this.driver.update(|window, cx| window.focused(cx));
    assert!(before.is_some());
    this.show_until_chosen();
    this.switcher(SwitcherView::cancel);
    assert_eq!(this.driver.update(|window, cx| window.focused(cx)), before);
}

#[test]
fn it_can_be_empty() {
    let mut this = Try::new();
    let nothing = this.switcher(|switcher, window, cx| {
        switcher.cycle(Direction::Next, Some(held()), None, Vec::new, window, cx)
    });
    assert!(!nothing);
    this.switcher(|switcher, window, cx| {
        switcher.show_until_chosen(None, vec![], window, cx);
    });
    assert!(this.is_shown());
    assert_eq!(this.driver.find(&names::SWITCHER_LIST), None);
    assert_eq!(this.driver.find(&names::SWITCHER_FOOTER), None);
    this.driver.press("down 1");
    assert!(this.is_shown());
    this.driver.press("enter");
    assert!(!this.is_shown());
    assert_eq!(this.opened(), []);
}

#[test]
fn it_names_keys_only_where_there_is_a_keyboard() {
    let mut this = Try::new();
    this.driver.update(|_, cx| cx.set_global(Pointer::Finger));
    this.show_until_chosen();
    assert!(this.driver.find(&names::SWITCHER_LIST).is_some());
    assert_eq!(this.driver.find(&names::SWITCHER_FOOTER), None);
    assert_eq!(this.driver.find(&names::switcher_key(1)), None);
}

#[test]
fn a_time_goes_on_while_it_is_shown() {
    let mut this = Try::after(Duration::from_secs(59));
    this.show_until_chosen();
    let row = names::switcher_row(&workspace("w1"));
    let mut heard = || this.driver.heard(&row).and_then(|row| row.label);
    let title = "Pinned with a pull request, owner/alpha, feature/pull-request, #12";
    assert_eq!(heard(), Some(format!("{title}, 47m")));
    this.driver.wait(Duration::from_secs(1));
    let mut heard = || this.driver.heard(&row).and_then(|row| row.label);
    assert_eq!(heard(), Some(format!("{title}, 48m")));
}
