//! The page about what the agents of a host are told and given, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings::host::{Change, HostSettings, ToolGroup, Tools};
use paseo_settings::skills::{State, Work};
use paseo_settings_view::{HostPage, Page, Reach, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::question::{NO, YES};
use paseo_ui::theme::Preference;
use sample::{App, host, shell};

const WIDE: Size<Pixels> = size(px(1200.), px(1500.));

struct Person {
    driver: Driver,
    app: App,
}

impl Person {
    fn new(prepare: impl FnOnce(&App)) -> Self {
        let mut own = None;
        let mut driver = Driver::open(WIDE, Preference::Auto, |window, cx| {
            let (shell, app) = shell(window, cx);
            own = Some(app);
            shell
        });
        let app = own.expect("it was opened");
        app.settings.skills.borrow_mut().state = State::UpToDate;
        prepare(&app);
        driver.update(|_, cx| {
            app.screen.update(cx, |screen, cx| {
                screen.open(Page::Host(HostPage::Tools), cx);
            });
        });
        let mut person = Self { driver, app };
        person.told(true);
        person
    }

    /// The daemon tells its settings.
    fn told(&mut self, has_groups: bool) {
        let settings = HostSettings {
            tools: Tools::new(true, has_groups, |_| None),
            system_prompt: "Be brief.".into(),
            ..HostSettings::default()
        };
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

    fn changes(&self) -> Vec<Change> {
        self.app.settings.changes.take()
    }
}

#[test]
fn agents_get_another_prompt() {
    let mut person = Person::new(|_| {});
    person.click(&names::EDIT_PROMPT);
    // Nothing is new yet.
    person.click(&names::SAVE_PROMPT);
    assert_eq!(person.changes(), []);
    person.click(&names::PROMPT);
    person.driver.press("secondary-a");
    person.driver.type_text("Be kind.");
    person.click(&names::SAVE_PROMPT);
    assert!(!person.has(&names::PROMPT_SHEET));
    assert_eq!(person.changes(), [Change::SystemPrompt("Be kind.".into())]);
}

#[test]
fn a_reset_leaves_what_was_typed_and_does_not_save_it() {
    let mut person = Person::new(|_| {});
    person.click(&names::EDIT_PROMPT);
    person.click(&names::PROMPT);
    person.driver.press("secondary-a");
    person.driver.type_text("Be kind.");
    person.click(&names::RESET_PROMPT);
    person.click(&names::SAVE_PROMPT);
    assert_eq!(person.changes(), []);
    let heard = person.driver.heard(&names::PROMPT);
    let shown = heard.and_then(|heard| heard.value);
    assert_eq!(shown.as_deref(), Some("Be kind."));
}

#[test]
fn a_press_on_the_switch_does_not_show_the_groups() {
    let mut person = Person::new(|_| {});
    let schedules = names::tool_group_switch(ToolGroup::Schedules);
    person.click(&names::TOOLS_SWITCH);
    assert_eq!(person.changes(), [Change::Tools(false)]);
    assert!(!person.has(&schedules));
    person.click(&names::TOOLS_ROW);
    person.click(&schedules);
    assert_eq!(
        person.changes(),
        [Change::ToolGroup(ToolGroup::Schedules, false)]
    );
    person.click(&names::TOOLS_ROW);
    assert!(!person.has(&schedules));
}

#[test]
fn an_older_daemon_has_only_the_group_for_the_browser() {
    let mut person = Person::new(|_| {});
    person.told(false);
    person.click(&names::TOOLS_ROW);
    assert!(person.has(&names::tool_group(ToolGroup::Browser)));
    assert!(!person.has(&names::tool_group(ToolGroup::Schedules)));
}

#[test]
fn what_went_wrong_stands_in_the_row() {
    let mut person = Person::new(|_| {});
    person
        .app
        .settings
        .refusal
        .set(Some("Host is not connected"));
    person.click(&names::TOOLS_SWITCH);
    let problem = names::text("Host is not connected");
    assert!(person.has(&problem));
    person.click(&names::TOOLS_SWITCH);
    assert!(!person.has(&problem));
}

#[test]
fn skills_are_removed_only_after_a_question() {
    let mut person = Person::new(|_| {});
    let state = |person: &Person| person.app.settings.skills.borrow().state;
    person.click(&names::SKILLS_SWITCH);
    person.click(&NO);
    assert_eq!(state(&person), State::UpToDate);
    person.click(&names::SKILLS_SWITCH);
    person.click(&YES);
    assert_eq!(state(&person), State::NotInstalled);
    person.click(&names::SKILLS_SWITCH);
    assert_eq!(state(&person), State::UpToDate);
}

#[test]
fn older_skills_are_updated() {
    let mut person = Person::new(|app| {
        let mut skills = app.settings.skills.borrow_mut();
        skills.state = State::Drifted;
        skills.work = vec![(Work::Update, "paseo".into())];
    });
    person.click(&names::UPDATE_SKILLS);
    person.click(&YES);
    assert!(!person.has(&names::UPDATE_SKILLS));
}

#[test]
fn a_skill_that_is_not_wanted_is_deleted_only_after_a_question() {
    let mut person = Person::new(|_| {});
    person.click(&names::CHOOSE_SKILLS);
    let one = names::skill("paseo-plugin");
    // They can't be chosen while all are.
    person.click(&one);
    person.click(&names::ALL_SKILLS);
    person.click(&one);
    person.click(&names::SAVE_SKILLS);
    person.click(&NO);
    assert!(person.has(&names::SKILLS_SHEET));
    person.click(&names::SAVE_SKILLS);
    person.click(&YES);
    assert!(!person.has(&names::SKILLS_SHEET));
    let agreed = person.app.settings.agreed.take();
    assert_eq!(agreed, [vec![], vec![], vec!["paseo-plugin".to_owned()]]);
    let selection = person.app.settings.skills.borrow().selection.clone();
    assert!(!selection.has("paseo-plugin") && selection.has("paseo-help"));
}

#[test]
fn nothing_can_be_changed_without_a_connection() {
    let mut person = Person::new(|_| {});
    let screen = person.app.screen.clone();
    person.driver.update(|_, cx| {
        let mut host = host(true);
        host.reach = Reach::Offline;
        screen.update(cx, |screen, cx| screen.set_host(Some(host), cx));
    });
    assert!(!person.has(&names::PROMPT_ROW));
    assert!(person.has(&names::SKILLS_UNAVAILABLE));
}

#[test]
fn skills_that_were_not_saved_can_be_tried_again() {
    let mut person = Person::new(|_| {});
    person.click(&names::CHOOSE_SKILLS);
    person.app.settings.refusal.set(Some("no room"));
    person.click(&names::SAVE_SKILLS);
    assert!(person.has(&names::SKILLS_SHEET));
    let problem = paseo_ui::card::text_name("Could not save your skill selection.");
    assert!(person.has(&problem));
    person.click(&names::SAVE_SKILLS);
    assert!(!person.has(&names::SKILLS_SHEET));
}

#[test]
fn what_was_not_saved_is_not_chosen_the_next_time() {
    let mut person = Person::new(|_| {});
    person.click(&names::CHOOSE_SKILLS);
    person.click(&names::ALL_SKILLS);
    person.click(&names::skill("paseo-plugin"));
    person.click(&names::CANCEL_SKILLS);
    person.click(&names::CHOOSE_SKILLS);
    // Nothing has to be deleted, as all are still wanted.
    person.click(&names::SAVE_SKILLS);
    assert!(!person.has(&names::SKILLS_SHEET));
    assert_eq!(person.app.settings.agreed.take(), [Vec::<String>::new()]);
}
