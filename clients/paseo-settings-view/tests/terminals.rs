//! The page about the terminals of a host, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings::host::{Change, HostSettings};
use paseo_settings::terminals::{Direction, Draft, ProfileChange};
use paseo_settings_view::{HostPage, Page, Reach, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::question::{NO, YES};
use paseo_ui::theme::Preference;
use sample::{App, host, profiles, shell};

const WIDE: Size<Pixels> = size(px(1200.), px(1500.));

struct Person {
    driver: Driver,
    app: App,
}

impl Person {
    fn new() -> Self {
        let mut own = None;
        let mut driver = Driver::open(WIDE, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        driver.update(|_, cx| {
            app.screen.update(cx, |screen, cx| {
                screen.open(Page::Host(HostPage::Terminals), cx);
            });
        });
        Self { driver, app }
    }

    fn told(&mut self, settings: HostSettings) {
        let screen = self.app.screen.clone();
        self.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_host_settings(settings, cx));
        });
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn value(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name).and_then(|heard| heard.value)
    }

    fn changes(&self) -> Vec<Change> {
        self.app.settings.changes.take()
    }

    fn profile_changes(&self) -> Vec<ProfileChange> {
        let changes = self.changes().into_iter().map(|change| match change {
            Change::TerminalProfile(change) => change,
            other => panic!("{other:?}"),
        });
        changes.collect()
    }
}

fn draft(name: &str, command: &str, args: &str) -> Draft {
    Draft {
        name: name.into(),
        command: command.into(),
        args: args.into(),
    }
}

#[test]
fn the_switch_asks_for_the_other_state() {
    let mut person = Person::new();
    person.click(&names::TERMINAL_HOOKS);
    assert_eq!(person.changes(), [Change::TerminalHooks(true)]);
    person.told(HostSettings {
        has_terminal_hooks: true,
        ..HostSettings::default()
    });
    person.click(&names::TERMINAL_HOOKS);
    assert_eq!(person.changes(), [Change::TerminalHooks(false)]);
}

#[test]
fn a_new_profile_is_written_with_the_keyboard_alone() {
    let mut person = Person::new();
    person.click(&names::ADD_PROFILE);
    // The first field has the keyboard, and Return goes on to the next one.
    person.driver.type_text("Mine");
    person.driver.press("enter");
    person.driver.type_text("vim");
    person.driver.press("enter");
    person.driver.type_text("-n notes.md");
    person.driver.press("enter");
    person.driver.wait(Duration::from_millis(400));
    assert!(!person.has(&names::PROFILE_SHEET));
    let add = ProfileChange::Add(draft("Mine", "vim", "-n notes.md"));
    assert_eq!(person.profile_changes(), [add]);
}

#[test]
fn a_profile_needs_a_name_and_a_command() {
    let mut person = Person::new();
    let (name, command) = (
        names::field_problem(&names::PROFILE_NAME),
        names::field_problem(&names::PROFILE_COMMAND),
    );
    person.click(&names::ADD_PROFILE);
    assert!(!person.has(&name) && !person.has(&command));
    person.click(&names::SAVE_PROFILE);
    assert!(person.has(&name) && person.has(&command));
    person.click(&names::PROFILE_NAME);
    person.driver.type_text("Mine");
    assert!(!person.has(&name) && person.has(&command));
    assert_eq!(person.changes(), []);
}

#[test]
fn a_failure_keeps_what_was_typed() {
    let mut person = Person::new();
    person.click(&names::edit_profile("codex"));
    let args = person.value(&names::PROFILE_ARGS);
    assert_eq!(args.as_deref(), Some("{{{prompt}}}"));
    person.click(&names::PROFILE_NAME);
    person.driver.press("secondary-a");
    person.driver.type_text("Mine");
    person.app.settings.refusal.set(Some("No room"));
    person.click(&names::SAVE_PROFILE);
    assert!(person.has(&names::PROFILE_PROBLEM));
    assert_eq!(person.value(&names::PROFILE_NAME).as_deref(), Some("Mine"));
    person.click(&names::SAVE_PROFILE);
    assert!(!person.has(&names::PROFILE_SHEET));
    let edit = ProfileChange::Edit("codex".into(), draft("Mine", "codex", "{{{prompt}}}"));
    assert_eq!(person.profile_changes(), [edit]);
}

#[test]
fn the_first_one_cannot_go_up_and_the_last_one_not_down() {
    let mut person = Person::new();
    let [first, last] = ["claude", "pi"];
    person.click(&names::raise_profile(first));
    person.click(&names::lower_profile(last));
    assert_eq!(person.changes(), []);
    person.click(&names::lower_profile(first));
    person.click(&names::raise_profile(last));
    let go = |id: &str, direction| ProfileChange::Move(id.into(), direction);
    let wanted = [go(first, Direction::Down), go(last, Direction::Up)];
    assert_eq!(person.profile_changes(), wanted);
}

#[test]
fn a_profile_is_removed_only_after_a_question() {
    let mut person = Person::new();
    person.click(&names::remove_profile("pi"));
    person.click(&NO);
    assert_eq!(person.changes(), []);
    person.click(&names::remove_profile("pi"));
    person.click(&YES);
    let remove = ProfileChange::Remove("pi".into());
    assert_eq!(person.profile_changes(), [remove]);
}

#[test]
fn nothing_is_added_before_the_daemon_told_what_there_is() {
    let mut person = Person::new();
    person.told(HostSettings::default());
    person.click(&names::ADD_PROFILE);
    assert!(!person.has(&names::PROFILE_SHEET));
    person.told(HostSettings {
        terminal_profiles: Some(vec![]),
        ..HostSettings::default()
    });
    person.click(&names::ADD_PROFILE);
    assert!(person.has(&names::PROFILE_SHEET));
}

#[test]
fn without_a_connection_there_is_nothing_to_change() {
    let mut person = Person::new();
    assert_eq!(profiles().len(), 4);
    let mut offline = host(true);
    offline.reach = Reach::Offline;
    let screen = person.app.screen.clone();
    person.driver.update(|_, cx| {
        screen.update(cx, |screen, cx| screen.set_host(Some(offline), cx));
    });
    assert!(person.has(&names::PROFILES_UNAVAILABLE));
    assert!(!person.has(&names::PROFILES) && !person.has(&names::TERMINAL_HOOKS));
}
