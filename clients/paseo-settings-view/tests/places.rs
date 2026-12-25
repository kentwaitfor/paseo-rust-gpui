//! Everything in the settings has to be where it is in the original.
//!
//! `clients/compare/measure-settings.mjs` measured it there. Text has made-up widths here, so of a
//! text its left end, its top and its height are compared.

mod sample;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{px, size};
use paseo_settings::{Device, ThemeChoice};
use paseo_settings_view::{AppPage, Choices, HostPage, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, SIDEBAR_SETTINGS};
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use sample::{App, Look, Place, host, looks, shell};

/// What the port does not have yet, or what has another name in it.
const MISSING: [&str; 7] = [
    "compact-shell",
    "wide-shell",
    "leading-region-slot",
    "composer-dock-header",
    "page-title",
    "settings-plugin-execution-bypass-row",
    "content-width-options",
];

const WIDE: [f32; 2] = [1200., 900.];
const PHONE: [f32; 2] = [390., 844.];

fn started([width, height]: [f32; 2]) -> (Driver, App) {
    let mut app = None;
    let slot = &mut app;
    let light = Preference::Always(ThemeName::Light);
    let driver = Driver::open(size(px(width), px(height)), light, |window, cx| {
        let (shell, own) = shell(window, cx);
        *slot = Some(own);
        shell
    });
    (driver, app.expect("it was opened"))
}

fn place(driver: &mut Driver, name: &Name) -> Option<Place> {
    let place = driver.find(name)?;
    let (origin, size) = (place.origin, place.size);
    Some([origin.x, origin.y, size.width, size.height].map(f32::from))
}

fn is_near(ours: Place, theirs: Place, sides: &[usize]) -> bool {
    let is_near = |side: &usize| (ours[*side] - theirs[*side]).abs() <= 0.5;
    sides.iter().all(is_near)
}

/// What can show this text. The name of a page is in its row and above its content.
fn names_of(text: &str) -> Vec<Name> {
    let app = AppPage::ALL.iter().map(|page| names::app_page(*page));
    let host = HostPage::ALL.iter().map(|page| names::host_page(*page));
    let rows = app.chain(host).map(|row| names::text(row.as_str()));
    let own = [names::text(text), names::text("title"), names::DETAIL_TITLE];
    let back = (text == "Back").then(|| names::text("back"));
    rows.chain(own).chain(back).collect()
}

fn wrong(look: &Look) -> Vec<String> {
    let (mut driver, app) = started(look.size);
    if let Some(page) = look.page() {
        driver.update(|_, cx| app.screen.update(cx, |screen, cx| screen.open(page, cx)));
    }
    let mut wrong = vec![];
    for (id, theirs) in &look.places {
        if MISSING.contains(&&**id) {
            continue;
        }
        let theirs: Place = serde_json::from_value(theirs.clone()).expect("four numbers");
        let (kind, rest) = id.split_once('-').expect("a longer name");
        let ours = place(&mut driver, &Name::of(kind, rest));
        // The title is as wide as its text.
        let sides: &[usize] = match id.as_str() {
            "settings-detail-header-title" => &[0, 1, 3],
            _ => &[0, 1, 2, 3],
        };
        if !ours.is_some_and(|ours| is_near(ours, theirs, sides)) {
            wrong.push(format!(
                "{} {id}: {ours:?} instead of {theirs:?}",
                look.name
            ));
        }
    }
    // The other pages, and what follows the themes, are still missing.
    let list = |(_, theirs): &&(String, Place)| {
        theirs[0] < 320. && look.size[0] > 500. || theirs[1] < 65. || look.page.is_none()
    };
    let is_appearance = look.page.as_deref() == Some("appearance");
    let themes = look.texts.iter().take_while(|(text, _)| text != "Fonts");
    let texts: Vec<_> = match is_appearance {
        true => themes.collect(),
        false => look.texts.iter().filter(list).collect(),
    };
    assert!(!texts.is_empty(), "{}", look.name);
    for (text, theirs) in texts {
        let mut ours = names_of(text).into_iter();
        let ours: Vec<_> = ours
            .by_ref()
            .filter_map(|name| place(&mut driver, &name))
            .collect();
        if !ours.iter().any(|ours| is_near(*ours, *theirs, &[0, 1, 3])) {
            wrong.push(format!("{} \"{text}\" is not at {theirs:?}", look.name));
        }
    }
    wrong
}

#[test]
fn everything_is_where_it_is_in_the_original() {
    let wrong: Vec<_> = looks().iter().flat_map(wrong).collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_theme_is_applied_and_kept() {
    let (mut driver, app) = started(WIDE);
    driver.click(&names::app_page(AppPage::Appearance));
    driver.click(&names::theme(ThemeChoice::Midnight.as_str()));
    let (chosen, shown) = driver.update(|_, cx| {
        let chosen = app.choices.read(cx).settings().theme;
        (chosen, cx.theme().colors.surface0)
    });
    assert_eq!(chosen, ThemeChoice::Midnight);
    assert_eq!(shown, ThemeName::Midnight.theme().colors.surface0);
    let again = Choices::load(Device::Desk, app.storage);
    assert_eq!(again.settings().theme, ThemeChoice::Midnight);
}

#[test]
fn a_wide_window_leaves_from_any_page() {
    let (mut driver, app) = started(WIDE);
    driver.click(&names::app_page(AppPage::Appearance));
    assert!(driver.find(&names::theme("dark")).is_some());
    driver.click(&names::BACK_TO_WORKSPACE);
    assert!(app.has_left.get());
}

#[test]
fn a_phone_goes_back_to_the_list_first() {
    let (mut driver, app) = started(PHONE);
    driver.click(&names::app_page(AppPage::Appearance));
    assert!(driver.find(&names::LIST).is_none());
    driver.click(&names::BACK);
    assert!(driver.find(&names::LIST).is_some());
    assert!(!app.has_left.get());
    driver.click(&names::BACK);
    assert!(app.has_left.get());
}

#[test]
fn the_list_fits_the_host() {
    let (mut driver, app) = started(WIDE);
    let mcp = names::host_page(HostPage::McpServer);
    assert!(driver.find(&mcp).is_some());
    let show = |driver: &mut Driver, host| {
        driver.update(|_, cx| {
            app.screen
                .update(cx, |screen, cx| screen.set_host(host, cx))
        });
    };
    show(&mut driver, Some(host(false)));
    assert!(driver.find(&mcp).is_none());
    show(&mut driver, None);
    assert!(driver.find(&names::HOST).is_none());
    assert!(driver.find(&names::ADD_HOST).is_some());
}

#[test]
fn the_shell_says_when_the_settings_are_wanted() {
    let asked = Rc::new(RefCell::new(vec![]));
    let heard = asked.clone();
    let light = Preference::Always(ThemeName::Light);
    let mut own = None;
    let slot = &mut own;
    let mut driver = Driver::open(size(px(1200.), px(900.)), light, |window, cx| {
        let mut shell = Shell::new(window, cx);
        shell.start(cx);
        cx.subscribe(&cx.entity(), move |_, _, what: &Asked, _| {
            heard.borrow_mut().push(*what);
        })
        .detach();
        *slot = Some(cx.entity());
        shell
    });
    driver.click(&SIDEBAR_SETTINGS);
    let key = if cfg!(target_os = "macos") {
        "cmd-,"
    } else {
        "ctrl-,"
    };
    driver.press(key);
    assert_eq!(asked.take(), [Asked::OpenSettings, Asked::ToggleSettings]);

    // The key also works while something fills the window.
    let shell = own.expect("it was opened");
    driver.update(|window, cx| {
        let view = cx.new(|_| gpui::EmptyView).into();
        shell.update(cx, |shell, cx| shell.show_in_front(view, window, cx));
    });
    assert!(driver.find(&SIDEBAR_SETTINGS).is_none());
    driver.press(key);
    assert_eq!(asked.take(), [Asked::ToggleSettings]);
    driver.update(|window, cx| shell.update(cx, |shell, cx| shell.leave_front(window, cx)));
    assert!(driver.find(&SIDEBAR_SETTINGS).is_some());
}
