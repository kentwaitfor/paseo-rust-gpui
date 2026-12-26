//! Everything in the settings has to be where it is in the original.
//!
//! `clients/compare/measure-settings.mjs` measured it there. Text has made-up widths here, so of a
//! text its left end, its top and its height are compared.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{px, size};
use paseo_settings::{
    ContentWidth, Device, Happening, SendBehavior, SyntaxTheme, ThemeChoice, Width,
};
use paseo_settings_view::{AppPage, Choices, HostPage, Page, SetupAgain, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, SIDEBAR_SETTINGS};
use paseo_ui::shell::{Asked, Shell};
use paseo_ui::theme::{ActiveTheme, Preference, ThemeName};
use sample::{App, Look, Place, host, keys, looks, measured, shell, way};

/// What the port does not have yet, or what has another name in it.
const MISSING: &[&str] = &[
    "compact-shell",
    "wide-shell",
    "leading-region-slot",
    "composer-dock-header",
    "page-title",
    // On a phone, only the head of the sheet has this name there.
    "script-edit-modal",
    "script-edit-modal-layer",
    "host-page-append-system-prompt-sheet",
    "metadata-generation-instructions-sheet",
    "metadata-generation-instructions-sheet-layer",
    "host-page-append-system-prompt-sheet-layer",
    "skill-selection-sheet-layer",
    "host-page-restart-recovery-sheet",
    "host-page-restart-recovery-sheet-layer",
    // The part of the page with the row that has this name and "toggle".
    "host-page-tools-row",
    // Around a field that is compared.
    "terminal-profile-name-field",
    "terminal-profile-command-field",
    "terminal-profile-args-field",
    // As wide as its text. See `beside`.
    "content-width-options",
    // It stands below what only the desktop app has.
    "vim-keybindings-toggle",
    // Around a card that is compared.
    "notifications-master-section",
    "notifications-events-section",
    "notifications-plugins-section",
    // Adding and removing a provider, and what starts the program of one to look for what is wrong.
    "provider-list-add",
    "provider-list-add-row",
    "provider-diagnostic-report",
    "provider-remove",
    // Around cards that are compared. They end with what is missing, or with a gap.
    "host-page-providers-card",
    "provider-list",
    "provider-detail-page",
    "provider-detail",
    "provider-models",
    "settings-row-error-dot",
    "add-custom-model-sheet-layer",
    // Only its head on a phone, as above.
    "add-custom-model-sheet",
];

/// Texts in rows that open something and in buttons, on the pages of the hosts, of the projects and
/// about the app. They have no name. What is around them is compared.
const UNNAMED: &[&str] = &[
    "What's new",
    // What is missing. See `MISSING`.
    "Provider",
    "Add provider",
    "Diagnostic report",
    "Troubleshooting",
    "Danger zone",
    "Remove provider",
    "Deletes this provider from config.json",
    // Many rows have it.
    "Not installed",
    // Both lists of models have them.
    "Own large",
    "own/large",
    "1",
    "1 · Checked just now",
    "Providers",
    "Add",
    // The button beside it is wider with made-up widths, so that it needs two lines.
    "Restart and also close every terminal running on this host.",
    "Online",
    "Restart",
    "Restart and close terminals",
    "Resume prompt",
    "Release notes for every version",
    "Active",
    "Add host",
    "Add route",
    "Append system prompt",
    "Edit",
    "Edit terminal profile",
    "Add custom model",
    "Space-separated arguments passed to the command",
    "Reset",
    "Skills",
    "Default",
    "Direct",
    "Hosts",
    "Parity",
    "Remove",
    "Server",
    "my-workspace",
    "v0.22.4",
    "B",
    "Cancel",
    "Docs",
    "Edit dev",
    "Projects",
    "Reload",
    "S",
    "Save",
    "blank",
    "broken",
    "shop",
];

/// Whether it is about the keys of a shortcut. The rest of the row is compared.
fn is_beside_shortcut(text: &str) -> bool {
    let is_key = text.chars().count() <= 3 || text.starts_with(['⌘', '⌥', '⌃', '⇧']);
    // Two shortcuts do the last one.
    let others = [
        "Rebind",
        "Clear",
        "Done",
        "Cancel",
        "Toggle Explorer sidebar",
    ];
    is_key || others.contains(&text)
}

/// These are as wide as their text, and some of them stand at the end of a line.
const WIDE_AS_TEXT: &[&str] = &[
    "sidebar-nav-section-footer-info",
    "community-links-github-star",
    "community-links-sponsor",
    "community-links-discord",
    "client-hosts-section-info",
    "client-host-detail-back",
    "client-host-detail-title",
    "client-host-add-route",
    "host-appearance-icon",
    "host-appearance-badge-display",
    "host-badge-srv_parity",
    "host-page-remove-host-button",
    "project-settings-back-link",
    "project-edit-button",
    "worktree-group-info",
    "scripts-group-info",
    "metadata-group-info",
    "save-button",
    "project-settings-remove-button",
    "invalid-callout-action-0",
    "script-edit-cancel",
    "script-edit-save",
    "host-page-restart-recovery-edit",
    "host-page-restart-recovery-save",
    "host-page-restart-button",
    "host-page-restart-close-terminals-button",
    "host-page-append-system-prompt-edit",
    "host-page-append-system-prompt-reset",
    "host-page-append-system-prompt-save",
    "provider-detail-back",
    "provider-detail-title",
    "provider-shown-models-reset",
    "provider-refresh",
    "metadata-generation-settings-info",
    "metadata-generation-mode",
    "metadata-generation-instructions-save",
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
    let own = [
        names::text(text),
        names::text("title"),
        names::DETAIL_TITLE,
        names::NO_PLUGINS,
    ];
    let back = (text == "Back").then(|| names::text("back"));
    rows.chain(own).chain(back).collect()
}

/// What stands at the end of a row, or in a line that is higher than its text. How wide it is
/// depends on its text.
fn beside(text: &str) -> Vec<Name> {
    let sizes = ["Interface size", "Content size", "Code size"];
    match text {
        "px" => sizes
            .map(|size| names::text(&format!("px of {size}")))
            .into(),
        "Default" | "Wide" | "Full" => vec![names::content_width(&text.to_lowercase())],
        "One" => vec![names::select("syntax")],
        "Name" => vec![names::HOST_LOOK_BADGE],
        "Echo" | "Broken" => vec![names::PROVIDER_TITLE],
        "Refresh" => vec![names::LOOK_AGAIN],
        "Default view" => vec![names::select("sidebar-view")],
        "v0.22.4" => vec![names::APP_VERSION],
        "System" => vec![names::select("language")],
        "Show" => vec![names::SETUP_AGAIN],
        "Run" => vec![names::RUN_DIAGNOSTIC],
        "Play test" => vec![names::TEST_AUDIO],
        "Automatic" => vec![names::metadata_mode("automatic")],
        "Manual" => vec![names::metadata_mode("preferred")],
        "Applied to all generated metadata on this host" => vec![paseo_ui::names::SHEET_SUBTITLE],
        "Star" => vec![names::STAR],
        "Sponsor" => vec![names::SPONSOR],
        "Community" => vec![names::COMMUNITY],
        "Enter" => vec![names::select("send-shortcut")],
        "Steer" => vec![names::select("send-behavior")],
        "Collapse turns" => vec![names::select("chat-display")],
        "Readable content and code preview" => vec![names::SAMPLE],
        _ => vec![],
    }
}

fn has_own_width(look: &Look) -> bool {
    let page = look.page.as_deref();
    matches!(
        page,
        Some(
            "hosts"
                | "hosts/projects"
                | "hosts/tools"
                | "hosts/terminals"
                | "hosts/daemon"
                | "hosts/providers"
                | "hosts/workspaces"
                | "about"
                | "general"
                | "shortcuts"
        )
    )
}

/// How much less high the line below the title of a sheet is here. The browser that measured this
/// sheet gave it 15 pixels. The one that measured the first setup on a phone gave it 14, as here.
fn below_subtitle(look: &Look, id: &str) -> f32 {
    let below = ["input-container", "input", "save"];
    let part = id.strip_prefix("metadata-generation-instructions-");
    if look.name == "instructions" && part.is_some_and(|part| below.contains(&part)) {
        1.
    } else {
        0.
    }
}

fn is_level(ours: Place, theirs: Place) -> bool {
    let middle = |place: Place| place[1] + place[3] / 2.;
    (middle(ours) - middle(theirs)).abs() <= 0.5
}

/// From the first text that needs another line with made-up widths down to the dialog, if one is
/// open.
fn too_long(look: &Look) -> Option<Range<f32>> {
    let long = [
        "Removes this ",
        "Fix the file",
        "Used across",
        "When the agent",
        "When a terminal command is waiting",
        "Collect connection",
        "Automatically archive clean",
        "Any connected host can run plugin code",
        "Free up memory",
        "Switch recent workspace (reverse)",
        // The texts below these are long.
        "System prompt",
        "Codex",
        "ACP agent process",
    ];
    // Also in a wide window. The text about all skills moves the whole dialog.
    let longer = ["Control Paseo", "All skills", "Get notifications"];
    let is_long = |text: &str| long.iter().any(|long| text.starts_with(long));
    let is_longer = |text: &str| longer.iter().any(|long| text.starts_with(long));
    let is_narrow = look.size[0] < 500.;
    let mut texts = look.texts.iter();
    let (_, first) = texts.find(|(text, _)| is_longer(text) || is_narrow && is_long(text))?;
    let dialog =
        texts.find(|(text, _)| matches!(text.as_str(), "Edit terminal profile" | "Resume prompt"));
    Some(first[1]..dialog.map_or(f32::MAX, |(_, place)| place[1]))
}

fn wrong(look: &Look) -> Vec<String> {
    let (mut driver, app) = started(look.size);
    if let Some(page) = look.page() {
        driver.update(|_, cx| app.screen.update(cx, |screen, cx| screen.open(page, cx)));
    }
    if look.page.as_deref() == Some("hosts") {
        driver.update(|_, cx| {
            app.screen
                .update(cx, |screen, cx| screen.set_known(vec![measured()], cx));
        });
        if look.name.trim_end_matches("-phone") == "host" {
            driver.click(&names::known_host("srv_parity"));
        }
    }
    for step in way(&look.name) {
        driver.click(&step);
        driver.wait(Duration::from_millis(400));
    }
    for key in keys(&look.name) {
        driver.press(key);
    }
    // A sheet comes from below.
    driver.wait(Duration::from_secs(1));
    // The text for the usual choice needs two lines with made-up widths, and this one does not.
    driver.update(|_, cx| {
        app.choices.update(cx, |choices, cx| {
            choices.change(|settings| settings.send_behavior = SendBehavior::Queue, cx);
        });
    });
    let mut wrong = vec![];
    for (id, theirs) in &look.places {
        if MISSING.contains(&&**id) {
            continue;
        }
        let mut theirs: Place = serde_json::from_value(theirs.clone()).expect("four numbers");
        theirs[1] -= below_subtitle(look, id);
        let (kind, rest) = id.split_once('-').expect("a longer name");
        let is_below = too_long(look)
            .is_some_and(|long| theirs[1] + theirs[3] > long.start && theirs[1] < long.end);
        let is_long = kind == "notifications" || has_own_width(look);
        if is_long && is_below {
            continue;
        }
        let ours = place(&mut driver, &Name::of(kind, rest));
        // The title is as wide as its text.
        let sides: &[usize] = match id.as_str() {
            "settings-detail-header-title" => &[0, 1, 3],
            id if WIDE_AS_TEXT.contains(&id) => &[1, 3],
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
    let is_done = matches!(
        look.page.as_deref(),
        Some(
            "general"
                | "appearance"
                | "sidebar"
                | "chat"
                | "shortcuts"
                | "notifications"
                | "hosts"
                | "hosts/projects"
                | "hosts/tools"
                | "hosts/terminals"
                | "hosts/daemon"
                | "hosts/providers"
                | "hosts/workspaces"
                | "about"
        )
    );
    let mut is_skipped = false;
    let is_shown = |(_, place): &&(String, Place)| {
        let long = too_long(look);
        is_skipped |= long.as_ref().is_some_and(|long| place[1] >= long.start);
        is_skipped &= long.is_none_or(|long| place[1] < long.end);
        !is_skipped
    };
    // Each piece of the code has its own there.
    let before_code = look
        .texts
        .iter()
        .take_while(|(text, _)| !text.starts_with("//"))
        // Above it, the desktop app also has where things open.
        .take_while(|(text, _)| text != "Editor")
        .filter(is_shown);
    let texts: Vec<_> = match is_done {
        true => before_code.collect(),
        false => look.texts.iter().filter(list).collect(),
    };
    assert!(!texts.is_empty(), "{}", look.name);
    for (text, theirs) in texts {
        let has_unnamed = has_own_width(look);
        // A browser doesn't tell where the text of a field is.
        if *theirs == [0.; 4] {
            continue;
        }
        let is_unnamed = has_unnamed && UNNAMED.contains(&&**text)
            || look.page.as_deref() == Some("shortcuts") && is_beside_shortcut(text);
        // The page says it once more, and only one of both can be found.
        let is_title = look.page.as_deref() == Some("about") && text == "This device";
        // The same for the row and its sheet.
        let is_title = is_title || look.name == "instructions" && text == "Instructions";
        if is_unnamed || is_title || text.starts_with("When the agent is running") {
            continue;
        }
        let mut ours = names_of(text).into_iter();
        let ours: Vec<_> = ours
            .by_ref()
            .filter_map(|name| place(&mut driver, &name))
            .collect();
        let mut beside = beside(text).into_iter();
        let is_beside = beside
            .any(|name| place(&mut driver, &name).is_some_and(|ours| is_level(ours, *theirs)));
        if !is_beside && !ours.iter().any(|ours| is_near(*ours, *theirs, &[0, 1, 3])) {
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
    assert!(app.left.get().is_some());
}

fn select_all(driver: &mut Driver) {
    driver.press(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
}

fn type_text(driver: &mut Driver, field: &Name, text: &str) {
    driver.click(field);
    select_all(driver);
    for letter in text.chars() {
        driver.press(&letter.to_string());
    }
}

#[test]
fn a_size_is_kept_when_its_field_is_left() {
    let (mut driver, app) = started(WIDE);
    driver.click(&names::app_page(AppPage::Appearance));
    let sizes = |driver: &mut Driver| {
        driver.update(|_, cx| {
            let sizes = cx.theme().font_sizes;
            [sizes.base, sizes.sm, sizes.content, sizes.code].map(f32::from)
        })
    };
    let lines = |driver: &mut Driver| {
        let [first, second] = [0, 1].map(|line| place(driver, &names::preview(line)));
        second.expect("a line")[1] - first.expect("a line")[1]
    };
    assert_eq!(lines(&mut driver), 18.);

    // The preview shows it at once, and the app when it is done.
    type_text(&mut driver, &names::CODE_SIZE, "1a6");
    assert_eq!(lines(&mut driver), 24.);
    assert_eq!(sizes(&mut driver), [14., 12., 15., 12.]);
    driver.press("enter");
    assert_eq!(sizes(&mut driver), [14., 12., 15., 16.]);

    // Too large a size becomes the largest one, and no size changes nothing.
    type_text(&mut driver, &names::INTERFACE_SIZE, "99");
    type_text(&mut driver, &names::CONTENT_SIZE, "x");
    driver.press("enter");
    let kept = driver.update(|_, cx| app.choices.read(cx).settings().interface_size.pixels());
    assert_eq!(sizes(&mut driver)[2], 15.);
    assert_eq!(sizes(&mut driver)[0], kept as f32);
    assert!(kept < 99);

    // Another theme keeps the sizes.
    let before = sizes(&mut driver);
    driver.click(&names::theme(ThemeChoice::Midnight.as_str()));
    assert_eq!(sizes(&mut driver), before);
}

#[test]
fn the_width_and_the_colors_of_code_are_kept() {
    let (mut driver, app) = started([1200., 1500.]);
    driver.click(&names::app_page(AppPage::Appearance));
    let width = |driver: &mut Driver| driver.update(|_, cx| cx.theme().content_width);
    assert_eq!(width(&mut driver), px(820.));
    driver.click(&names::content_width("wide"));
    assert_eq!(width(&mut driver), px(1200.));
    driver.click(&names::theme(ThemeChoice::Midnight.as_str()));
    assert_eq!(width(&mut driver), px(1200.));
    driver.click(&names::select("syntax"));
    driver.click(&names::answer("nord"));
    let settings = driver.update(|_, cx| app.choices.read(cx).settings().clone());
    assert_eq!(settings.content_width, ContentWidth::Chosen(Width::Wide));
    assert_eq!(settings.syntax_theme, SyntaxTheme::Nord);
}

#[test]
fn what_is_chosen_for_chats_is_kept() {
    let (mut driver, app) = started([1200., 1500.]);
    driver.click(&names::app_page(AppPage::Chat));
    let settings =
        |driver: &mut Driver| driver.update(|_, cx| app.choices.read(cx).settings().clone());
    let before = settings(&mut driver);
    driver.click(&names::THOUGHTS);
    driver.click(&names::select("send-behavior"));
    driver.click(&names::answer("queue"));
    type_text(&mut driver, &names::SCROLLBACK, "500");
    driver.press("enter");
    let after = settings(&mut driver);
    assert_ne!(after.expands_thoughts, before.expands_thoughts);
    assert_eq!(after.send_behavior, SendBehavior::Queue);
    assert_eq!(after.scrollback.lines(), 500);
    driver.click(&names::THOUGHTS);
    let after = settings(&mut driver);
    assert_eq!(after.expands_thoughts, before.expands_thoughts);
}

#[test]
fn what_is_told_is_kept() {
    let (mut driver, app) = started([1200., 1500.]);
    driver.click(&names::app_page(AppPage::Notifications));
    let wanted = |driver: &mut Driver| {
        driver.update(|_, cx| app.choices.read(cx).settings().notifications.clone())
    };
    let finished = names::happening(Happening::AgentFinished);
    driver.click(&finished);
    assert!(wanted(&mut driver).tells(Happening::AgentFinished));
    driver.click(&names::PLUGIN_NOTIFICATIONS);
    assert!(!wanted(&mut driver).plugins.are_on);
    assert!(driver.find(&names::NO_PLUGINS).is_none());
    // While all are off, nothing else can be changed.
    driver.click(&names::NOTIFICATIONS);
    driver.click(&finished);
    let wanted = wanted(&mut driver);
    assert!(!wanted.are_on);
    assert!(wanted.tells(Happening::AgentFinished));
}

#[test]
fn the_usage_leaves_the_sidebar_and_comes_back() {
    let (mut driver, app) = started(WIDE);
    driver.click(&names::app_page(AppPage::Sidebar));
    let is_shown = |driver: &mut Driver| {
        driver.update(|_, cx| app.choices.read(cx).settings().sidebar_footer.shows_usage())
    };
    assert!(is_shown(&mut driver));
    driver.click(&names::SHOW_USAGE);
    assert!(!is_shown(&mut driver));
    let again = Choices::load(Device::Desk, app.storage.clone());
    assert!(!again.settings().sidebar_footer.shows_usage());
    driver.click(&names::SHOW_USAGE);
    assert!(is_shown(&mut driver));
}

#[test]
fn a_phone_goes_back_to_the_list_first() {
    let (mut driver, app) = started(PHONE);
    driver.click(&names::app_page(AppPage::Appearance));
    assert!(driver.find(&names::LIST).is_none());
    driver.click(&names::BACK);
    assert!(driver.find(&names::LIST).is_some());
    assert_eq!(app.left.get(), None);
    driver.click(&names::BACK);
    assert!(app.left.get().is_some());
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

#[test]
fn the_first_setup_can_be_seen_again_once_there_is_a_host() {
    let (mut driver, app) = started([1200., 900.]);
    let asked = Rc::new(RefCell::new(0));
    let heard = asked.clone();
    driver.update(|_, cx| {
        cx.subscribe(&app.screen, move |_, _: &SetupAgain, _| {
            *heard.borrow_mut() += 1;
        })
        .detach();
        app.screen.update(cx, |screen, cx| {
            screen.open(Page::App(AppPage::General), cx);
            screen.set_known(vec![], cx);
        });
    });
    driver.click(&names::SETUP_AGAIN);
    assert_eq!(asked.take(), 0);
    driver.update(|_, cx| {
        app.screen
            .update(cx, |screen, cx| screen.set_known(vec![measured()], cx));
    });
    driver.click(&names::SETUP_AGAIN);
    assert_eq!(asked.take(), 1);
}

#[test]
fn a_font_with_an_open_quote_is_not_taken() {
    let (mut driver, app) = started([1200., 1500.]);
    driver.click(&names::app_page(AppPage::Appearance));
    for field in [names::INTERFACE_FONT, names::CODE_FONT] {
        let kept = |driver: &mut Driver| {
            driver.update(|_, cx| {
                let settings = app.choices.read(cx).settings();
                let font = if field == names::INTERFACE_FONT {
                    settings.interface_font.as_str()
                } else {
                    settings.code_font.as_str()
                };
                font.to_owned()
            })
        };
        driver.click(&field);
        driver.type_text("'Fira Code', monospace");
        driver.press("enter");
        assert_eq!(kept(&mut driver), "'Fira Code', monospace");
        type_text(&mut driver, &field, "'foo");
        driver.press("enter");
        assert_eq!(kept(&mut driver), "'Fira Code', monospace");
        // The field shows what is kept: its end is typed on.
        driver.click(&field);
        select_all(&mut driver);
        driver.press("right");
        driver.type_text(", serif");
        driver.press("enter");
        assert_eq!(kept(&mut driver), "'Fira Code', monospace, serif");
        // Nothing means the font of the app.
        type_text(&mut driver, &field, "x");
        driver.press("backspace");
        driver.press("enter");
        assert_eq!(kept(&mut driver), "");
    }
}

#[test]
fn the_size_of_the_interface_counts_for_the_settings_too() {
    let (mut driver, _) = started([1200., 1500.]);
    driver.click(&names::app_page(AppPage::Appearance));
    let title = |driver: &mut Driver| {
        let title = names::text("Theme");
        place(driver, &title).expect("a title")[3]
    };
    let before = title(&mut driver);
    let mut heights = Vec::new();
    for size in ["21", "10"] {
        type_text(&mut driver, &names::INTERFACE_SIZE, size);
        driver.press("tab");
        heights.push(title(&mut driver));
    }
    assert!(
        heights[0] > before && before > heights[1],
        "{before} {heights:?}"
    );
}

/// As in Paseo, a phone has other places in its sidebar. Without plugins there are none to choose.
#[test]
fn the_places_of_the_sidebar_follow_the_width_of_the_window() {
    let (mut driver, _) = started(WIDE);
    driver.click(&names::app_page(AppPage::Sidebar));
    assert!(driver.find(&names::SIDEBAR_FOOTER).is_some());
    driver.resize(size(px(354.), px(760.)));
    assert!(driver.find(&names::text("Sidebar view")).is_some());
    assert!(driver.find(&names::SIDEBAR_FOOTER).is_none());
    driver.resize(size(px(1280.), px(900.)));
    assert!(driver.find(&names::SIDEBAR_FOOTER).is_some());
}
