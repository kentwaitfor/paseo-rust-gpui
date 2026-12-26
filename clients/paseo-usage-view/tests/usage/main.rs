//! The usage in the sidebar, in its dialog and among the settings, used as a person would. The
//! cases follow the original's own tests in a browser.

mod sample;

use std::time::Duration;

use gpui::{point, px};
use paseo_ui::names::SIDEBAR_USAGE;
use paseo_usage::list::Wanted;
use paseo_usage::{Pin, Pinned, ReportId};
use paseo_usage_view::{Lines, Setting, names};
use serde_json::{Value, json};

use sample::{
    DESK, Daemons, FIRST, PHONE, SECOND, Try, available, claude, codex, told, weekly, window, with,
};

const MINUTE: Duration = Duration::from_secs(60);

const ON: Setting = Setting {
    is_supported: true,
    is_on: Some(true),
};

fn window_pin(source: &str, id: &str) -> paseo_ui::names::Name {
    names::pin(&Pin {
        source: source.into(),
        what: Pinned::Window(id.into()),
    })
}

fn balance_pin(source: &str, id: &str) -> paseo_ui::names::Name {
    names::pin(&Pin {
        source: source.into(),
        what: Pinned::Balance(id.into()),
    })
}

fn id(id: &str) -> ReportId {
    id.into()
}

fn all(is_forced: bool) -> Wanted {
    Wanted {
        only: None,
        is_forced,
    }
}

#[test]
fn what_is_pinned_shows_in_the_sidebar_and_follows_the_dialog() {
    let mut on = Try::open(DESK, Daemons::new(&[claude(), codex()]));
    let everything = "Usage: Claude Session 31% used, Claude Weekly 54% used, \
                      Codex Session 7% used, Codex Weekly 12% used";
    assert_eq!(on.summary(), everything);
    on.open_dialog();
    assert_eq!(
        on.cards(&["claude:default", "codex:default"]),
        ["claude:default", "codex:default"]
    );
    let weekly_of_claude = window_pin("claude", "weekly");
    let is_on = |on: &mut Try| on.driver.heard(&weekly_of_claude).unwrap().is_on;
    assert_eq!(is_on(&mut on), Some(true));
    assert_eq!(on.label(&weekly_of_claude), "Pin Claude Weekly, 54% used");
    on.click(&weekly_of_claude);
    on.click(&window_pin("codex", "session"));
    assert_eq!(is_on(&mut on), Some(false));
    let left = "Usage: Claude Session 31% used, Codex Weekly 12% used";
    assert_eq!(on.summary(), left);

    on.click(&names::OPTIONS);
    // There is only one host.
    assert!(!on.sees(&names::OPTIONS_HOST) && !on.sees(&names::CHECK_USAGE));
    on.click(&names::DISPLAY_REMAINING);
    let left = "Usage: Claude Session 69% left, Codex Weekly 88% left";
    assert_eq!(on.summary(), left);
    on.press("escape");
    assert_eq!(on.label(&weekly_of_claude), "Pin Claude Weekly, 46% left");

    let kept = on.kept();
    let mut on = Try::open_with(DESK, Daemons::new(&[claude(), codex()]), &kept, Lines::One);
    assert_eq!(on.summary(), left);
    on.open_dialog();
    on.click(&window_pin("claude", "five_hour"));
    on.click(&window_pin("codex", "weekly"));
    assert_eq!(on.summary(), "Usage", "there is nothing to sum up");
}

#[test]
fn a_card_is_asked_for_again_by_itself() {
    let daemons = Daemons::new(&[
        weekly("alpha:a", "Alpha plan", 31),
        weekly("beta:b", "Beta", 12),
    ]);
    let mut on = Try::open(DESK, daemons);
    on.open_dialog();
    assert_eq!(
        on.daemons.asked.borrow().as_slice().last().unwrap().1,
        all(false)
    );
    let before = on.daemons.count();
    on.daemons
        .tell(FIRST, &[weekly("alpha:a", "Alpha plan", 58)]);
    let refresh = names::refresh(&id("alpha:a"));
    assert_eq!(on.label(&refresh), "Refresh Alpha plan");
    on.click(&refresh);
    let asked = on.daemons.asked.borrow()[before..].to_vec();
    let one = Wanted {
        only: Some(id("alpha:a")),
        is_forced: true,
    };
    assert_eq!(asked, [(FIRST.to_owned(), one)]);
    assert_eq!(
        on.summary(),
        "Usage: Alpha plan Weekly 58% used, Beta Weekly 12% used"
    );

    // What is known stays when it fails.
    on.daemons.fail(Some("the network is gone"));
    on.click(&refresh);
    assert!(on.sees(&names::REFRESH_TROUBLE) && !on.sees(&names::REFRESH_ALL_TROUBLE));
    let both = "Usage: Alpha plan Weekly 58% used, Beta Weekly 12% used";
    assert_eq!(on.summary(), both);

    // The host reaches it, but the source does not tell.
    on.daemons.fail(None);
    let old = weekly("alpha:a", "Alpha plan", 58);
    let failed = json!({
        "fetchedAt": "2026-01-01T00:05:00.000Z",
        "report": { "status": "error", "error": "503" },
        "lastSuccessful": { "fetchedAt": old["fetchedAt"], "report": old["report"] },
    });
    on.daemons.tell(FIRST, &[with(old, &failed)]);
    on.click(&refresh);
    assert!(!on.sees(&names::REFRESH_TROUBLE) && on.sees(&names::TROUBLE));
    assert_eq!(on.summary(), format!("{both}, Unable to refresh usage"));
    assert!(on.sees(&names::summary_error(&id("alpha:a"))));
    assert!(!on.sees(&names::summary_error(&id("beta:b"))));
}

#[test]
fn all_cards_are_asked_for_again() {
    let daemons = Daemons::new(&[weekly("alpha:a", "Alpha", 31), weekly("beta:b", "Beta", 12)]);
    let mut on = Try::open(DESK, daemons);
    on.open_dialog();
    // They come in another order, and stay in that of the alphabet.
    on.daemons.tell(
        FIRST,
        &[weekly("beta:b", "Beta", 22), weekly("alpha:a", "Alpha", 41)],
    );
    on.click(&names::REFRESH_ALL);
    assert_eq!(on.daemons.asked.borrow().last().unwrap().1, all(true));
    assert_eq!(on.cards(&["beta:b", "alpha:a"]), ["alpha:a", "beta:b"]);
    assert_eq!(
        on.summary(),
        "Usage: Alpha Weekly 41% used, Beta Weekly 22% used"
    );

    on.daemons.fail(Some("no"));
    let before = on.daemons.count();
    on.click(&names::REFRESH_ALL);
    assert!(on.sees(&names::REFRESH_ALL_TROUBLE));
    assert_eq!(on.cards(&["beta:b", "alpha:a"]).len(), 2);
    assert_eq!(on.daemons.count(), before + 1, "the user would try again");
    on.daemons.fail(None);
    on.click(&names::REFRESH_ALL);
    assert!(!on.sees(&names::REFRESH_ALL_TROUBLE));
}

#[test]
fn a_host_that_fails_is_asked_again_before_it_says_so() {
    let daemons = Daemons::new(&[weekly("alpha:a", "Alpha", 31)]);
    daemons.fail(Some("the network is gone"));
    let mut on = Try::open(DESK, daemons);
    on.open_dialog();
    assert!(!on.sees(&names::TROUBLE_ALL), "it still tries");
    for seconds in [1, 2, 4] {
        on.driver.wait(Duration::from_secs(seconds));
        on.settle();
    }
    assert!(on.sees(&names::TROUBLE_ALL));
    assert_eq!(on.daemons.count(), 4);
    assert_eq!(on.summary(), "Usage");
    on.daemons.fail(None);
    on.click(&names::TRY_AGAIN);
    assert_eq!(on.cards(&["alpha:a"]), ["alpha:a"]);
    assert_eq!(on.summary(), "Usage: Alpha Weekly 31% used");
}

#[test]
fn a_card_can_be_hidden_and_dragged() {
    let cards = ["alpha:a", "beta:home", "beta:work"];
    let account = |of: &str, used| {
        let told = weekly(&format!("beta:{of}"), "Beta", used);
        with(told, &json!({ "account": { "label": of } }))
    };
    let reports = [
        account("work", 12),
        weekly("alpha:a", "Alpha", 31),
        account("home", 20),
    ];
    let mut on = Try::open(DESK, Daemons::new(&reports));
    on.open_dialog();
    assert_eq!(on.cards(&cards), cards);
    on.click(&names::OPTIONS);
    on.click(&names::OPTIONS_SOURCES);
    let work = names::source_choice(&id("beta:work"));
    on.click(&work);
    assert!(on.sees(&work), "the user can go on");
    on.press("escape");
    assert!(on.sees(&names::DIALOG) && !on.sees(&names::OPTIONS_MENU));
    assert_eq!(on.cards(&cards), ["alpha:a", "beta:home"]);
    assert_eq!(
        on.summary(),
        "Usage: Alpha Weekly 31% used, Beta (home) Weekly 20% used"
    );

    let grip = names::grip(&id("beta:home"));
    assert_eq!(on.label(&grip), "Reorder Beta (home)");
    let from = on.driver.find(&grip).unwrap().center();
    let to = on.driver.find(&names::report(&id("alpha:a"))).unwrap();
    let to = point(from.x, to.origin.y + px(8.));
    on.driver.carry(from, to);
    on.driver.let_go(to);
    on.settle();
    assert_eq!(on.cards(&cards), ["beta:home", "alpha:a"]);
    assert_eq!(
        on.summary(),
        "Usage: Beta (home) Weekly 20% used, Alpha Weekly 31% used"
    );

    let kept = on.kept();
    let mut on = Try::open_with(DESK, Daemons::new(&reports), &kept, Lines::One);
    on.open_dialog();
    assert_eq!(on.cards(&cards), ["beta:home", "alpha:a"]);
}

/// Two that the user uses, and two that their sources don't show at first.
fn four() -> [Value; 4] {
    let rejected = json!({
        "status": "unavailable", "problem": { "kind": "rejected", "status": 403 },
    });
    let off = json!({ "defaultEnabled": false });
    [
        claude(),
        codex(),
        with(told("copilot:default", "GitHub Copilot", &rejected), &off),
        with(weekly("cursor:default", "Cursor", 18), &off),
    ]
}

#[test]
fn the_user_chooses_the_sources() {
    let every = [
        "claude:default",
        "codex:default",
        "copilot:default",
        "cursor:default",
    ];
    let choices = every.map(|own| names::source_choice(&id(own)));
    for size in [DESK, PHONE] {
        let mut on = Try::open(size, Daemons::new(&four()));
        on.open_dialog();
        assert_eq!(on.cards(&every), ["claude:default", "codex:default"]);
        on.click(&names::OPTIONS);
        on.click(&names::OPTIONS_SOURCES);
        let is_on = choices
            .clone()
            .map(|own| on.driver.heard(&own).unwrap().is_on.unwrap_or_default());
        assert_eq!(is_on, [true, true, false, false]);
        on.click(&choices[3]);
        assert!(on.summary().ends_with("Cursor Weekly 18% used"));
        for shown in [0, 1, 3] {
            on.click(&choices[shown]);
        }
        assert_eq!(on.kept()["cardVisibility"]["claude:default"], json!(false));
        on.press("escape");
        if on.sees(&names::OPTIONS_MENU) {
            on.press("escape");
        }
        assert!(on.sees(&names::ALL_HIDDEN));
        on.click(&names::CHOOSE_SOURCES);
        assert!(on.sees(&names::OPTIONS_SOURCES));
    }
}

#[test]
fn a_host_can_be_told_to_look_no_longer() {
    let daemons = Daemons::new(&[claude(), codex()]);
    daemons.set_setting(ON);
    let mut on = Try::open(DESK, daemons);
    on.open_dialog();
    on.click(&names::OPTIONS);
    on.daemons.fail(Some("this device may not"));
    on.click(&names::CHECK_USAGE);
    assert!(on.sees(&names::CHECK_USAGE_TROUBLE));
    on.daemons.fail(None);
    on.click(&names::CHECK_USAGE);
    on.press("escape");
    assert!(on.sees(&names::TURN_ON) && !on.sees(&names::REFRESH_ALL));
    assert!(on.sees(&names::OPTIONS));
    assert_eq!(on.summary(), "Usage");
    let before = on.daemons.count();
    on.driver.wait(6 * MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), before);

    on.daemons.fail(Some("this device may not"));
    on.click(&names::TURN_ON);
    assert!(on.sees(&names::TURN_ON_TROUBLE));
    on.daemons.fail(None);
    on.click(&names::TURN_ON);
    assert_eq!(on.cards(&["claude:default"]).len(), 1);
    // Another device changes it.
    on.daemons.set_setting(Setting {
        is_on: Some(false),
        ..ON
    });
    on.settle();
    assert!(on.sees(&names::TURN_ON) && !on.sees(&names::TURN_ON_TROUBLE));
    on.daemons.set_setting(ON);
    on.settle();
    assert_eq!(on.cards(&["claude:default"]).len(), 1);
}

#[test]
fn an_older_host_is_not_asked() {
    let daemons = Daemons::new(&[claude()]);
    daemons.hosts.borrow_mut()[0].host.reports = false;
    let mut on = Try::open(DESK, daemons);
    assert_eq!(on.summary(), "Usage");
    on.open_dialog();
    assert!(on.sees(&names::MESSAGE));
    assert!(!on.sees(&names::OPTIONS) && !on.sees(&names::REFRESH_ALL));
    assert_eq!(on.daemons.count(), 0);
}

#[test]
fn the_host_of_the_dialog_is_that_of_the_sidebar() {
    let first = weekly("alpha:a", "Alpha", 31);
    let second = weekly("beta:b", "Beta", 12);
    for size in [DESK, PHONE] {
        let mut on = Try::open(
            size,
            Daemons::two(std::slice::from_ref(&first), std::slice::from_ref(&second)),
        );
        assert_eq!(on.summary(), "Usage: Alpha Weekly 31% used");
        on.open_dialog();
        assert!(on.sees(&names::host(FIRST)));
        on.daemons.is_held.set(true);
        on.click(&names::OPTIONS);
        on.click(&names::OPTIONS_HOST);
        on.click(&names::host_choice(SECOND));
        assert!(on.sees(&names::DIALOG));
        assert!(on.sees(&names::host(SECOND)) && on.sees(&names::MESSAGE));
        assert!(!on.sees(&names::report(&id("alpha:a"))));
        on.daemons.is_held.set(false);
        on.settle();
        assert_eq!(on.cards(&["alpha:a", "beta:b"]), ["beta:b"]);
        assert_eq!(on.summary(), "Usage: Beta Weekly 12% used");
        assert_eq!(on.kept()["serverId"], json!(SECOND));
    }
}

#[test]
fn the_sidebar_asks_every_five_minutes_while_it_is_to_see() {
    let mut on = Try::open(DESK, Daemons::new(&[weekly("alpha:a", "Alpha", 31)]));
    assert_eq!(on.daemons.count(), 1);
    on.daemons.tell(FIRST, &[weekly("alpha:a", "Alpha", 42)]);
    // It is not asked sooner when it was away.
    on.see_row(false);
    on.driver.wait(Duration::from_secs(20));
    on.see_row(true);
    on.driver.wait(4 * MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), 1);
    on.driver.wait(MINUTE);
    on.settle();
    assert_eq!(
        (on.daemons.count(), on.daemons.asked.borrow()[1].1.clone()),
        (2, all(false))
    );
    assert_eq!(on.summary(), "Usage: Alpha Weekly 42% used");
    on.see_row(false);
    on.driver.wait(10 * MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), 2);
    on.see_row(true);
    on.settle();
    assert_eq!(on.daemons.count(), 3, "what it knows is old");

    // It comes back to a source that failed sooner.
    let failed = told(
        "alpha:a",
        "Alpha",
        &json!({ "status": "error", "error": "503" }),
    );
    on.daemons.tell(FIRST, &[failed]);
    on.driver.wait(5 * MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), 4);
    on.driver.wait(MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), 5);
}

#[test]
fn a_hidden_window_asks_nothing() {
    let mut on = Try::open(DESK, Daemons::new(&[weekly("alpha:a", "Alpha", 31)]));
    on.driver.hide(true);
    on.driver.wait(4 * MINUTE);
    on.driver.hide(false);
    on.settle();
    // Nobody waits longer because of that.
    assert_eq!(on.daemons.count(), 1);
    on.driver.wait(MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), 2);
    on.driver.hide(true);
    on.driver.wait(20 * MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), 2);
    on.driver.hide(false);
    on.driver.wait(Duration::from_millis(1100));
    on.settle();
    assert_eq!(on.daemons.count(), 3);
}

#[test]
fn the_keyboard_arranges_the_cards_too() {
    let reports = ["alpha:a", "beta:b", "gamma:c"].map(|id| weekly(id, id, 10));
    let cards = ["alpha:a", "beta:b", "gamma:c"];
    let mut on = Try::open(DESK, Daemons::new(&reports));
    on.open_dialog();
    let grip = names::grip(&id("alpha:a"));
    for _ in 0..9 {
        if on.driver.has_focus(&grip) {
            break;
        }
        on.press("tab");
    }
    assert!(on.driver.has_focus(&grip));
    let before = on.kept();
    on.press("space");
    on.press("down");
    on.press("down");
    on.press("up");
    assert_eq!(on.kept(), before, "nothing is dropped yet");
    on.press("enter");
    assert_eq!(on.cards(&cards), ["beta:b", "alpha:a", "gamma:c"]);
    // The keyboard is still there. The dialog closes with the key that leaves the card.
    assert!(on.driver.has_focus(&grip));
    on.press("enter");
    on.press("down");
    on.press("escape");
    assert!(!on.sees(&names::DIALOG));
    on.open_dialog();
    assert_eq!(on.cards(&cards), ["beta:b", "alpha:a", "gamma:c"]);
}

/// More than the dialog shows at once, by their names in the alphabet.
fn many() -> (Vec<Value>, Vec<String>) {
    let ids: Vec<_> = ('a'..='l').map(|name| format!("{name}:{name}")).collect();
    let reports = ids.iter().map(|id| weekly(id, &id[..1], 10)).collect();
    (reports, ids)
}

#[test]
fn the_dialog_scrolls_along_with_a_card_that_the_keyboard_has() {
    let (reports, ids) = many();
    let mut on = Try::open(DESK, Daemons::new(&reports));
    on.open_dialog();
    let first = id(&ids[0]);
    let grip = names::grip(&first);
    for _ in 0..9 {
        if on.driver.has_focus(&grip) {
            break;
        }
        on.press("tab");
    }
    let dialog = on.driver.find(&names::DIALOG).unwrap();
    let second = names::report(&id(&ids[1]));
    let before = on.driver.find(&second).unwrap().top();
    on.press("space");
    for _ in 1..ids.len() {
        on.press("down");
        on.driver.wait(Duration::from_millis(400));
        let card = on.driver.find(&names::report(&first)).unwrap();
        assert!(card.top() > dialog.top() && card.top() < dialog.bottom());
    }
    let moved = before - on.driver.find(&second).unwrap().top();
    assert!(moved > dialog.size.height / 2., "{moved:?}");
    on.press("space");
    on.settle();
    let cards: Vec<_> = ids.iter().map(String::as_str).collect();
    let mut expected = cards.clone();
    expected.rotate_left(1);
    assert_eq!(on.cards(&cards), expected);
}

#[test]
fn the_dialog_scrolls_while_the_mouse_holds_a_card_near_its_edge() {
    let (reports, ids) = many();
    let mut on = Try::open(DESK, Daemons::new(&reports));
    on.open_dialog();
    let first = id(&ids[0]);
    let from = on.driver.find(&names::grip(&first)).unwrap().center();
    let dialog = on.driver.find(&names::DIALOG).unwrap();
    let edge = point(from.x, dialog.bottom() - px(90.));
    on.driver.carry(from, point(from.x, from.y + px(10.)));
    on.driver.carry_on(edge);
    let card = names::report(&first);
    let there = on.driver.find(&card).unwrap().top();
    on.driver.wait(Duration::from_secs(5));
    // It stays under the mouse while the others go by.
    let now = on.driver.find(&card).unwrap().top();
    assert!((now - there).abs() < px(1.), "{there:?} {now:?}");
    on.driver.let_go(edge);
    on.settle();
    let cards: Vec<_> = ids.iter().map(String::as_str).collect();
    let place = on.cards(&cards).iter().position(|id| *id == ids[0]);
    assert!(place > Some(8), "{place:?}");
}

#[test]
fn what_a_host_tells_by_itself_shows_at_once() {
    let reports = [weekly("alpha:a", "Alpha", 31), weekly("beta:b", "Beta", 7)];
    let mut on = Try::open(DESK, Daemons::new(&reports));
    on.driver.wait(2 * MINUTE);
    on.push(&weekly("alpha:a", "Alpha", 64));
    assert_eq!(
        on.summary(),
        "Usage: Alpha Weekly 64% used, Beta Weekly 7% used"
    );
    assert_eq!(on.daemons.count(), 1);
    // The others don't wait longer for that.
    on.driver.wait(3 * MINUTE);
    on.settle();
    assert_eq!(on.daemons.count(), 2);
}

/// What Claude, Codex, OpenRouter and Cursor tell of money besides.
fn with_balances() -> [Value; 4] {
    let balances = |mut told: Value, balances: Value| {
        told["report"]["balances"] = balances;
        told
    };
    let extra = json!([{
        "id": "extra", "label": "Extra usage", "shortLabel": "extra", "used": 14,
        "remaining": 36, "limit": 50, "unit": "usd",
    }]);
    let credits = json!([{
        "id": "credits", "label": "Credits", "shortLabel": "cr", "remaining": 420,
        "unit": "credits",
    }]);
    let spent = json!([{
        "id": "daily", "label": "Spent today (UTC)", "shortLabel": "today", "used": 1.25,
        "unit": "usd",
    }]);
    let plan = json!([{
        "id": "plan", "label": "Plan usage", "shortLabel": "", "used": 23.5, "limit": 50,
        "unit": "usd",
    }]);
    let total = [window("plan_usage", "Total", "mo", 47)];
    [
        balances(claude(), extra),
        balances(codex(), credits),
        balances(available("openrouter:key", "OpenRouter", &[]), spent),
        balances(available("cursor:default", "Cursor", &total), plan),
    ]
}

#[test]
fn values_wrap_to_a_second_line_that_stays() {
    let mut on = Try::open(DESK, Daemons::new(&with_balances()));
    let height = |on: &mut Try| f32::from(on.driver.find(&SIDEBAR_USAGE).unwrap().size.height);
    assert_eq!(height(&mut on), 28.);
    on.open_dialog();
    let extra = balance_pin("claude", "extra");
    assert_eq!(on.label(&extra), "Pin Claude Extra usage, $14.00 / $50.00");
    assert_eq!(on.driver.heard(&extra).unwrap().is_on, Some(false));
    let more = [
        ("codex", "credits"),
        ("openrouter", "daily"),
        ("cursor", "plan"),
    ];
    for pin in [extra]
        .into_iter()
        .chain(more.map(|(of, id)| balance_pin(of, id)))
    {
        // They are further down than the dialog reaches.
        if on.driver.find(&pin).unwrap().origin.y > px(760.) {
            on.driver.scroll(&names::DIALOG_BODY, -400.);
            on.settle();
        }
        on.click(&pin);
    }
    let summary = on.summary();
    assert!(
        summary.contains("Claude Extra usage $14.00 / $50.00"),
        "{summary}"
    );
    assert!(summary.contains("Codex Credits 420 left"), "{summary}");
    assert_eq!(height(&mut on), 44.);
    assert_eq!(on.lines.borrow().as_slice(), [Lines::Two]);

    // It has the same height while nothing is known yet, and nothing moves when only some is.
    let (kept, daemons) = (on.kept(), Daemons::new(&with_balances()));
    daemons.is_held.set(true);
    let mut on = Try::open_with(DESK, daemons, &kept, Lines::Two);
    assert!(on.sees(&names::SKELETON));
    assert_eq!(height(&mut on), 44.);
    on.daemons.is_held.set(false);
    on.settle();
    assert!(!on.sees(&names::SKELETON));
    assert_eq!(height(&mut on), 44.);
    assert!(on.lines.borrow().is_empty());
}

#[test]
fn a_report_that_comes_before_the_others_is_a_card_already() {
    let daemons = Daemons::new(&[claude(), codex()]);
    daemons.is_held.set(true);
    daemons.told_before.borrow_mut().push(codex());
    let mut on = Try::open(DESK, daemons);
    assert!(on.sees(&names::SKELETON), "the sidebar waits for all");
    on.click(&SIDEBAR_USAGE);
    let both = ["claude:default", "codex:default"];
    assert_eq!(on.cards(&both), ["codex:default"]);
    on.daemons.is_held.set(false);
    on.settle();
    assert_eq!(on.cards(&both), both);
    assert!(!on.sees(&names::SKELETON));
}

#[test]
fn without_the_sidebar_nothing_can_be_pinned() {
    let mut on = Try::open(DESK, Daemons::new(&[claude()]));
    on.show_page(FIRST);
    assert!(on.sees(&names::SECTION));
    let weekly = window_pin("claude", "weekly");
    assert_eq!(on.driver.heard(&weekly).unwrap().is_on, Some(true));
    on.click(&names::OPTIONS);
    on.click(&names::IN_SIDEBAR);
    on.press("escape");
    assert!(
        on.driver
            .heard(&weekly)
            .is_none_or(|own| own.is_on.is_none())
    );
    on.click(&names::OPTIONS);
    on.click(&names::IN_SIDEBAR);
    on.press("escape");
    assert_eq!(on.driver.heard(&weekly).unwrap().is_on, Some(true));
}

#[test]
fn the_settings_show_the_host_that_they_are_about() {
    let (first, second) = (weekly("alpha:a", "Alpha", 31), weekly("beta:b", "Beta", 12));
    let mut on = Try::open(DESK, Daemons::two(&[first], &[second]));
    on.show_page(SECOND);
    assert_eq!(on.cards(&["alpha:a", "beta:b"]), ["beta:b"]);
    on.click(&names::OPTIONS);
    assert!(!on.sees(&names::OPTIONS_HOST));
}

#[test]
fn what_is_wrong_with_an_account_is_told_on_its_card() {
    let problem = json!({
        "status": "unavailable",
        "problem": { "kind": "no_quota", "detail": "No active coding plan" },
    });
    let failed = json!({ "status": "error", "error": "503" });
    let reports = [
        told("alpha:a", "Alpha", &problem),
        told("beta:b", "Beta", &failed),
    ];
    let mut on = Try::open(DESK, Daemons::new(&reports));
    on.open_dialog();
    assert_eq!(on.cards(&["alpha:a", "beta:b"]).len(), 2);
    assert!(on.sees(&names::NOTICE) || on.sees(&names::TROUBLE));
    assert!(
        !on.sees(&names::FRESHNESS),
        "a mouse finds it at the button"
    );
    let mut on = Try::open(PHONE, Daemons::new(&[claude()]));
    on.open_dialog();
    assert!(on.sees(&names::FRESHNESS));
}
