//! The cases of the original's own tests of cards, pins and the summary.

use jiff::Zoned;
use jiff::tz::TimeZone;
use paseo_usage::card::{Card, Status};
use paseo_usage::summary::{Item, Layout, Source, Value as Shown, Widths, can_pin, label, sources};
use paseo_usage::{DisplayAs, Drop, Pin, Pinned, Preferences, Report, ReportId, Tone, list};
use serde_json::{Value, json};

const START: &str = "2026-01-01T00:00:00.000Z";

fn told(source: &str, label: &str, account: &str, report: &Value) -> Value {
    let name = if account.is_empty() {
        "default"
    } else {
        account
    };
    let account = if account.is_empty() {
        json!({})
    } else {
        json!({ "label": account })
    };
    json!({
        "id": format!("{source}:{name}"),
        "sourceId": source,
        "sourceLabel": label,
        "account": account,
        "fetchedAt": START,
        "report": report,
    })
}

fn read(told: Value) -> Report {
    serde_json::from_value::<paseo_protocol::UsageReportEntry>(told)
        .unwrap()
        .into()
}

fn windows(source: &str, label: &str, account: &str, windows: &Value) -> Report {
    let report = json!({ "status": "available", "windows": windows });
    read(told(source, label, account, &report))
}

fn weekly(source: &str, label: &str, account: &str) -> Report {
    let weekly = json!([{ "id": "weekly", "label": "Weekly", "summary": true, "usedPct": 40 }]);
    windows(source, label, account, &weekly)
}

fn claude() -> Report {
    let both = json!([
        { "id": "five-hour", "label": "Session", "shortLabel": "5h", "usedPct": 31 },
        { "id": "weekly", "label": "Weekly", "shortLabel": "wk", "usedPct": 80 },
    ]);
    windows("claude", "Claude", "", &both)
}

fn codex() -> Report {
    let weekly = json!([{ "id": "weekly", "label": "Weekly", "remainingPct": 88 }]);
    windows("codex", "Codex", "", &weekly)
}

fn pin(source: &str, window: &str) -> Pin {
    Pin {
        source: source.into(),
        what: Pinned::Window(window.into()),
    }
}

fn pinned(pins: &[(&str, &str)]) -> Preferences {
    Preferences {
        pins: Some(pins.iter().map(|(source, id)| pin(source, id)).collect()),
        ..Preferences::default()
    }
}

fn order(ids: &[&str]) -> Vec<ReportId> {
    ids.iter().map(|id| ReportId((*id).into())).collect()
}

fn ids<'a>(reports: &[&'a Report]) -> Vec<&'a str> {
    reports.iter().map(|own| own.id.0.as_str()).collect()
}

fn texts(sources: &[Source]) -> Vec<(&str, Vec<&str>)> {
    sources
        .iter()
        .map(|own| {
            let values = own.values.iter().map(|value| value.text.as_str());
            (own.id.0.as_str(), values.collect())
        })
        .collect()
}

fn at(time: &str) -> Zoned {
    let time: jiff::Timestamp = time.parse().unwrap();
    time.to_zoned(TimeZone::UTC)
}

#[test]
fn cards_go_by_name_until_the_user_arranges_them() {
    let reports = [
        weekly("codex", "Codex", ""),
        weekly("claude", "Claude", "work"),
        weekly("copilot", "Copilot", ""),
        weekly("claude", "Claude", "personal"),
    ];
    let mut preferences = Preferences::default();
    assert_eq!(
        ids(&preferences.arranged(&reports)),
        [
            "claude:personal",
            "claude:work",
            "codex:default",
            "copilot:default"
        ]
    );
    preferences.order = order(&["copilot:default", "claude:work"]);
    assert_eq!(
        ids(&preferences.arranged(&reports)),
        [
            "copilot:default",
            "claude:work",
            "claude:personal",
            "codex:default"
        ]
    );
}

#[test]
fn moving_a_card_keeps_what_another_host_shows() {
    let mut preferences = Preferences::default();
    let mut drop = |moved: &str, after: &[&str]| {
        preferences.arrange(Drop {
            moved: &ReportId(moved.into()),
            after: &order(after),
        });
        preferences.clone()
    };
    drop("codex", &["codex", "claude", "gemini"]);
    let since = drop("copilot", &["copilot", "claude"]);
    assert_eq!(
        since.order,
        order(&["codex", "copilot", "claude", "gemini"])
    );

    let mut preferences = Preferences {
        order: order(&["codex", "gemini", "copilot"]),
        ..Preferences::default()
    };
    preferences.arrange(Drop {
        moved: &ReportId("codex".into()),
        after: &order(&["copilot", "codex"]),
    });
    assert_eq!(preferences.order, order(&["gemini", "copilot", "codex"]));
}

#[test]
fn a_source_that_is_not_in_use_stays_hidden_until_the_user_wants_it() {
    let mut idle = weekly("copilot", "GitHub Copilot", "");
    idle.is_on = Some(false);
    let reports = [weekly("codex", "Codex", ""), idle];
    let mut preferences = Preferences::default();
    assert_eq!(ids(&preferences.shown(&reports)), ["codex:default"]);
    assert_eq!(sources(&reports, &preferences).len(), 1);
    preferences.show(ReportId("copilot:default".into()), true);
    preferences.show(ReportId("codex:default".into()), false);
    assert_eq!(ids(&preferences.shown(&reports)), ["copilot:default"]);
}

#[test]
fn the_first_change_of_a_pin_keeps_the_others() {
    let reports = [claude(), codex()];
    let mut preferences = Preferences::default();
    let pins = [pin("claude", "five-hour"), pin("codex", "weekly")];
    assert_eq!(preferences.pins(&reports), pins);
    preferences.toggle_pin(pins[0].clone(), &reports);
    assert_eq!(preferences.pins.as_deref(), Some(&pins[1..]));
    preferences.toggle_pin(pins[1].clone(), &reports);
    let again = Preferences::read(&preferences.to_value());
    assert_eq!(again.pins(&reports), []);
    assert_eq!(again, preferences);
}

#[test]
fn preferences_of_earlier_versions_can_be_read() {
    let weekly = json!([{ "sourceId": "codex", "windowId": "weekly" }]);
    let codex = Some(vec![pin("codex", "weekly")]);
    for (kept, pins) in [
        (json!({ "pinned": [] }), None),
        (json!({ "pinned": weekly }), codex),
        (json!({ "pins": [], "pinned": weekly }), Some(vec![])),
        (json!({ "pins": null, "pinned": weekly }), None),
        (json!({ "pins": "bad", "pinned": weekly }), None),
    ] {
        assert_eq!(Preferences::read(&kept).pins, pins, "{kept}");
    }
    let old = json!({ "displayAs": "remaining", "serverId": "host", "cardsOff": ["a"] });
    let old = Preferences::read(&old);
    assert_eq!(
        (old.display, old.host.as_deref()),
        (DisplayAs::Remaining, Some("host"))
    );
    assert_eq!(old.cards.get(&ReportId("a".into())), Some(&false));
    let bad = json!({ "displayAs": "used", "cardOrder": "bad", "cardVisibility": [1] });
    assert_eq!(Preferences::read(&bad), Preferences::default());
    assert_eq!(Preferences::read(&Value::Null), Preferences::default());
}

#[test]
fn a_balance_is_not_the_window_with_its_name() {
    let kept = json!({ "pins": [
        { "sourceId": "codex", "windowId": "weekly" },
        { "sourceId": "codex", "balanceId": "weekly" },
    ] });
    let preferences = Preferences::read(&kept);
    let pins = preferences.pins.clone().unwrap();
    assert_ne!(pins[0], pins[1]);
    assert_eq!(preferences.to_value()["pins"], kept["pins"]);
}

#[test]
fn the_sidebar_shows_what_is_pinned_of_every_account() {
    let of_work = json!([
        { "id": "empty", "label": "Empty" },
        { "id": "weekly", "label": "Weekly", "usedPct": 90 },
    ]);
    let empty = json!([{ "id": "empty", "label": "Empty" }]);
    let reports = [
        claude(),
        codex(),
        windows("claude", "Claude", "work", &of_work),
        windows("empty", "Empty", "", &empty),
    ];
    let shown = sources(&reports, &Preferences::default());
    assert_eq!(
        texts(&shown),
        [
            ("claude:default", vec!["31%", "80%"]),
            ("claude:work", vec!["90%"]),
            ("codex:default", vec!["12%"]),
        ]
    );
    assert_eq!(
        shown[0].values[1],
        Shown {
            label: "Claude Weekly 80% used".into(),
            text: "80%".into(),
            short_label: "wk".into(),
            compact_label: "wk".into(),
            meter: Some((80., Tone::Warning)),
        }
    );
    assert_eq!(shown[1].values[0].label, "Claude (work) Weekly 90% used");
    let left = Preferences {
        display: DisplayAs::Remaining,
        ..pinned(&[("claude", "five-hour"), ("codex", "weekly")])
    };
    let shown = sources(&reports[..2], &left);
    assert_eq!(
        label(&shown),
        "Usage: Claude Session 69% left, Codex Weekly 88% left"
    );
}

#[test]
fn a_short_label_can_name_its_period() {
    let window = |(id, short): (usize, &str)| {
        json!({
            "id": id.to_string(), "label": "Any", "shortLabel": short,
            "summary": true, "usedPct": 10,
        })
    };
    let labels = [
        ("5h", "5h"),
        ("wk Opus", "wk"),
        ("Code review wk", "wk"),
        ("Gemini Models weekly", "wk"),
        ("Gemini Models 5h", "5h"),
        ("Monthly", "mo"),
        ("Premium requests", ""),
        ("", ""),
    ];
    let own: Vec<_> = labels
        .iter()
        .map(|(short, _)| *short)
        .enumerate()
        .map(window)
        .collect();
    let mixed = windows("mixed", "Mixed", "", &json!(own));
    let shown = sources(&[mixed], &Preferences::default());
    let found: Vec<_> = shown[0]
        .values
        .iter()
        .map(|own| (own.short_label.as_str(), own.compact_label.as_str()))
        .collect();
    assert_eq!(found, labels);
}

#[test]
fn balances_show_what_there_is_to_say() {
    let report = json!({ "status": "available", "windows": [], "balances": [
        { "id": "a", "label": "Extra", "shortLabel": "extra", "used": 25, "limit": 50, "unit": "usd" },
        { "id": "b", "label": "Credits", "remaining": 420, "unit": "credits" },
        { "id": "c", "label": "Spend", "used": 3.2, "unit": "usd" },
        { "id": "d", "label": "Limit", "limit": 50, "unit": "usd" },
    ] });
    let report = read(told("claude", "Claude", "", &report));
    let balances = report.snapshot().unwrap().values.balances.clone();
    let can: Vec<_> = balances.iter().map(can_pin).collect();
    assert_eq!(can, [true, true, true, false]);
    let preferences = Preferences {
        pins: Some(
            balances
                .iter()
                .map(|own| Pin::balance(&report, own))
                .collect(),
        ),
        ..Preferences::default()
    };
    let shown = sources(std::slice::from_ref(&report), &preferences);
    assert_eq!(
        texts(&shown),
        [("claude:default", vec!["$25/$50", "420", "$3.20"])]
    );
    let card = Card::of(&report, DisplayAs::Used, &at(START));
    let rows: Vec<_> = card
        .rows
        .iter()
        .map(|row| (row.value.as_str(), row.meter))
        .collect();
    let meter = Some((50., Tone::Default));
    assert_eq!(
        rows,
        [
            ("$25.00 / $50.00", meter),
            ("420 left", None),
            ("$3.20", None),
            ("— / $50.00", None)
        ]
    );
}

#[test]
fn values_from_before_a_failure_stay() {
    let last = |own: Value| json!({ "fetchedAt": START, "report": own["report"] });
    let good = |source, label, used| {
        let report = json!({ "status": "available", "windows": [
            { "id": "weekly", "label": "Weekly", "usedPct": used },
        ] });
        told(source, label, "", &report)
    };
    let mut expired = good("claude", "Claude", 31);
    expired["lastSuccessful"] = last(expired.clone());
    expired["report"] = json!({ "status": "unavailable", "problem": {
        "kind": "expired", "expiresAt": START, "refreshedBy": "claude",
    } });
    let mut failed = good("codex", "Codex", 12);
    failed["lastSuccessful"] = last(failed.clone());
    failed["report"] = json!({ "status": "error", "error": "Store deleted" });
    let reports = [read(expired), read(failed)];
    let shown = sources(&reports, &Preferences::default());
    let errors: Vec<_> = shown.iter().map(|own| own.has_error).collect();
    assert_eq!(errors, [false, true]);
    assert!(label(&shown).ends_with("12% used, Unable to refresh usage"));

    let now = at("2026-01-01T02:00:00Z");
    let card = Card::of(&reports[0], DisplayAs::Used, &now);
    assert_eq!(card.status, Some(Status::Unavailable));
    assert_eq!(
        card.messages,
        ["Login expired 2h ago. Run claude to refresh it."]
    );
    assert_eq!(card.freshness, "Last updated 2h ago");
    let card = Card::of(&reports[1], DisplayAs::Used, &now);
    assert_eq!((card.status, card.rows.len()), (Some(Status::Error), 1));
    assert_eq!(card.messages, ["Store deleted"]);
}

#[test]
fn a_card_says_whether_the_window_lasts() {
    let day = json!([{
        "id": "day", "label": "Daily", "usedPct": 80,
        "resetsAt": "2026-01-01T12:00:00Z", "durationSeconds": 86400,
    }]);
    let report = windows("claude", "Claude", "", &day);
    // The day began twelve hours before the reading, so that 80% are used in half of it.
    let card = Card::of(&report, DisplayAs::Used, &at("2026-01-01T00:30:00Z"));
    let row = &card.rows[0];
    assert_eq!(
        row.points,
        ["resets in 11h 30m", "12:00 PM", "runs out 3:00 AM"]
    );
    assert_eq!(row.meter, Some((80., Tone::Danger)));
    assert_eq!(
        row.pin_label(&report),
        "Pin Claude Daily, 80% used · resets in 11h 30m · 12:00 PM · runs out 3:00 AM"
    );
    // A failure since hides the estimate.
    let mut reports = [report];
    let tried = reports.clone();
    list::failed(&mut reports, &tried);
    let card = Card::of(&reports[0], DisplayAs::Used, &at("2026-01-01T00:30:00Z"));
    assert_eq!(card.rows[0].points.len(), 2);
    assert_eq!(card.rows[0].meter, Some((80., Tone::Warning)));
}

#[test]
fn a_card_can_have_something_to_know() {
    let mut asked = told("a", "Antigravity", "", &json!({ "status": "not_fetched" }));
    asked["refresh"] = json!("manual");
    let card = Card::of(&read(asked), DisplayAs::Used, &at(START));
    assert_eq!(
        card.notice.as_deref(),
        Some("Not checked yet. Antigravity usage updates only when you refresh it.")
    );
    assert!(!card.is_fetched && card.messages.is_empty());

    let mut waits = told(
        "c",
        "Claude",
        "",
        &json!({ "status": "available", "windows": [] }),
    );
    waits["refreshDeferred"] =
        json!({ "reason": "Rate limited by Claude.", "retryAt": "2026-01-01T00:10:00Z" });
    let waits = read(waits);
    let card = |report: &Report, time| Card::of(report, DisplayAs::Used, &at(time));
    assert_eq!(card(&waits, START).notice, None);
    assert_eq!(
        card(&waits, START).freshness,
        "Updated just now · Retrying in 10m"
    );
    let waits = waits.acknowledged();
    assert_eq!(
        card(&waits, START).notice.as_deref(),
        Some("Rate limited · retrying in 10m")
    );
    assert_eq!(card(&waits, "2026-01-01T00:10:00Z").notice, None);
}

#[test]
fn the_sidebar_waits_for_the_first_list() {
    let shown = sources(&[claude()], &Preferences::default());
    assert_eq!(Item::of(vec![], true, true), Item::Loading);
    assert_eq!(Item::of(vec![], false, false), Item::Loading);
    assert_eq!(Item::of(vec![], false, true), Item::Entry);
    let summary = Item::of(shown.clone(), false, false);
    let is_complete = false;
    assert_eq!(
        summary,
        Item::Summary {
            sources: shown,
            is_complete
        }
    );
}

#[test]
fn the_layout_that_says_most_wins() {
    let both = sources(
        &[claude()],
        &pinned(&[("claude", "five-hour"), ("claude", "weekly")]),
    );
    let widths = |labels, compact, values| Widths {
        labels,
        compact,
        values,
    };
    for (widths, sources, available, layout) in [
        (widths(200., 200., 120.), &both[..], 240., Layout::Meters),
        (widths(200., 200., 120.), &both, 239., Layout::Labels),
        (widths(200., 200., 120.), &both, 199., Layout::Values),
        (widths(200., 200., 120.), &both, 119., Layout::Wrapped),
        (widths(485., 388., 268.), &both, 399., Layout::Compact),
        (widths(485., 388., 268.), &both, 387., Layout::Values),
        (widths(220., 120., 120.), &both, 180., Layout::Values),
        (widths(300., 300., 300.), &[], 300., Layout::Labels),
        (widths(300., 300., 300.), &[], 299., Layout::Wrapped),
    ] {
        assert_eq!(
            widths.choose(available, sources),
            layout,
            "{widths:?} {available}"
        );
    }
}
