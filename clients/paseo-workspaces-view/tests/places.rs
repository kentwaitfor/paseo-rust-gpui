//! Everything in the list has to be where it is in the original.
//!
//! `clients/compare/measure-workspaces.mjs` measured it there. Text has made-up widths here, so what
//! depends on them is compared from top to bottom only.

#[allow(dead_code, reason = "the other test uses the rest")]
mod sample;

use std::time::Duration;

use paseo_ui::names::SIDEBAR_WORKSPACES;
use sample::{Look, measured, named, started};

/// What this list does not have, or not yet.
const MISSING: [&str; 4] = [
    "project-status-dot",
    "status-ring",
    "sidebar-phone-",
    // It has a height only while a message covers the end of the list.
    "sidebar-toast-clearance",
];

/// Where it is from left to right depends on the text in it or before it.
fn follows_text(name: &str, look: &Look) -> bool {
    let on_line = [
        "sidebar-workspace-checks-",
        "workspace-service",
        "sidebar-workspace-waiting-count-",
        "sidebar-workspace-heartbeat-count-",
        "sidebar-project-chevron-",
    ];
    on_line.iter().any(|start| name.starts_with(start))
        || name.ends_with("-header-title")
        || name.ends_with("-header-chevron")
        // On a phone, only a number beside it takes room from it.
        || name.starts_with("sidebar-workspace-title-")
            && (!look.is_phone() || name.ends_with(":w7") || name.ends_with(":w19"))
}

/// Where it is from top to bottom depends on how high a line of the font is.
fn follows_lines(name: &str, look: &Look) -> bool {
    name.starts_with("hover-card-")
        || name == "workspace-hover-card" && look.name == "card-at-the-end"
}

fn wrong(look: &Look) -> Vec<String> {
    let (mut driver, _app) = started(look);
    assert!(driver.find(&SIDEBAR_WORKSPACES).is_some());
    for name in &look.press {
        driver.click(&named(name));
        driver.wait(Duration::from_secs(1));
    }
    if let Some(name) = &look.hover {
        driver.hover(&named(name));
        driver.wait(Duration::from_secs(1));
    }
    let known = |name: &str| !MISSING.iter().any(|missing| name.starts_with(missing));
    let places = look.places.iter().filter(|(name, _)| known(name));
    let places = places.filter_map(|(name, place)| {
        let theirs: [f32; 4] = serde_json::from_value(place.clone()).expect("four numbers");
        let ours = driver.find(&named(name)).map(|place| {
            let (origin, size) = (place.origin, place.size);
            [origin.x, origin.y, size.width, size.height].map(f32::from)
        });
        let is_near = |at: usize| ours.is_some_and(|ours| (ours[at] - theirs[at]).abs() <= 0.5);
        let sides: &[usize] = match follows_text(name, look) {
            true => &[1, 3],
            false => &[0, 1, 2, 3],
        };
        let fits = match name.as_str() {
            _ if follows_lines(name, look) => is_near(0) && is_near(2),
            "workspace-hover-card" => is_near(0) && is_near(1) && is_near(2),
            _ => sides.iter().all(|side| is_near(*side)),
        };
        (!fits).then(|| format!("{} {name}: {ours:?} instead of {theirs:?}", look.name))
    });
    places.collect()
}

#[test]
fn everything_is_where_it_is_in_the_original() {
    let wrong: Vec<_> = measured().looks.iter().flat_map(wrong).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
