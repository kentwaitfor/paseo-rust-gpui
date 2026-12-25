//! The page about the providers of a host, used without a window.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Pixels, Size, px, size};
use paseo_settings::host::{Change, HostSettings};
use paseo_settings::providers::{Choices, Chosen, Model, Provider, ProviderChange, Status};
use paseo_settings_view::{HostPage, Page, names};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, SHEET_BACK, SHEET_CLOSE};
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use sample::{App, shell};

const WIDE: Size<Pixels> = size(px(1200.), px(1500.));

struct Person {
    driver: Driver,
    app: App,
}

fn model(id: &str) -> Model {
    Model {
        id: id.into(),
        label: format!("The {id}"),
        description: None,
    }
}

fn provider(id: &str, status: Status, models: &[&str]) -> Provider {
    Provider {
        id: id.into(),
        label: format!("My {id}"),
        is_on: true,
        status,
        models: models.iter().map(|id| model(id)).collect(),
        answered: None,
        docs: None,
    }
}

fn chosen(added: &[&str], shown: &[&str]) -> HostSettings {
    let own = Chosen {
        added: added.iter().map(|id| model(id)).collect(),
        shown: shown.iter().map(|id| (*id).into()).collect(),
    };
    HostSettings {
        providers: Choices {
            of: [("one".into(), own)].into(),
            has_shown: true,
        },
        ..HostSettings::default()
    }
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
                // Nothing is told about another host yet.
                screen.set_host_store(Some(app.settings.clone()), cx);
                screen.open(Page::Host(HostPage::Providers), cx);
            });
        });
        Self { driver, app }
    }

    fn choose(&mut self, settings: HostSettings) {
        let screen = self.app.screen.clone();
        self.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_host_settings(settings, cx));
        });
    }

    fn tell(&mut self, told: Result<Vec<Provider>, String>) {
        let screen = self.app.screen.clone();
        self.driver.update(|_, cx| {
            screen.update(cx, |screen, cx| screen.set_providers(told, cx));
        });
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_millis(400));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn says(&mut self, text: &str) -> bool {
        self.has(&names::text(text))
    }

    /// What was asked of the only provider with models.
    fn changes(&self) -> Vec<ProviderChange> {
        let changes = self.app.settings.changes.take();
        let changes = changes.into_iter().map(|change| match change {
            Change::Provider(id, change) if id == "one" => change,
            other => panic!("{other:?}"),
        });
        changes.collect()
    }

    /// The models that can be checked, from top to bottom.
    fn order(&mut self, ids: &[&str]) -> Vec<String> {
        let mut places: Vec<_> = ids
            .iter()
            .filter_map(|id| Some((self.driver.find(&names::shown_model(id))?.top(), *id)))
            .collect();
        places.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a place"));
        places.into_iter().map(|(_, id)| id.to_owned()).collect()
    }
}

#[test]
fn a_list_says_how_each_provider_is() {
    let mut person = Person::new();
    assert!(person.has(&names::NO_PROVIDERS_YET));
    let mut off = provider("off", Status::Unavailable, &[]);
    off.is_on = false;
    person.tell(Ok(vec![
        provider("one", Status::Ready, &["a", "b"]),
        provider("broken", Status::Failed(Some("No way".into())), &[]),
        provider("gone", Status::Unavailable, &[]),
        off,
    ]));
    for text in ["2 models", "No way", "Not installed", "Disabled"] {
        assert!(person.says(text), "{text}");
    }
    assert!(person.has(&names::provider_switch("off")));
    assert!(!person.has(&names::provider_switch("gone")));
    // The switch does not open the page.
    person.click(&names::provider_switch("one"));
    assert_eq!(person.changes(), [ProviderChange::Turn(false)]);
    assert!(!person.has(&names::PROVIDER_DETAIL));
}

#[test]
fn a_page_shows_what_there_is_about_a_provider() {
    let mut person = Person::new();
    let mut broken = provider("broken", Status::Failed(None), &[]);
    broken.docs = Some("https://example.com".into());
    person.tell(Ok(vec![
        provider("one", Status::Ready, &["a"]),
        broken,
        provider("gone", Status::Unavailable, &[]),
    ]));
    person.click(&names::provider("broken"));
    assert!(person.has(&names::PROVIDER_PROBLEM) && person.says("Unknown error"));
    // Those that a person added can still be changed.
    assert!(person.has(&names::ADD_MODEL) && !person.has(&names::MODELS));
    assert!(person.says("Provider status") && person.has(&names::PROVIDER_DOCS));
    person.click(&names::LOOK_AGAIN);
    assert_eq!(person.app.settings.looked.take(), ["broken"]);
    person.click(&names::PROVIDER_BACK);
    person.click(&names::provider("gone"));
    assert!(!person.has(&names::ADD_MODEL) && !person.has(&names::PROVIDER_PROBLEM));
    person.click(&names::PROVIDER_BACK);
    person.click(&names::provider("one"));
    assert!(person.has(&names::MODELS) && !person.says("Provider status"));
    // It left the host while its page was open.
    person.tell(Ok(vec![]));
    assert!(person.says("This provider isn't on this host"));
}

#[test]
fn checked_models_come_first_later() {
    let ids = ["a", "b", "c"];
    let mut person = Person::new();
    person.choose(chosen(&[], &["c"]));
    person.tell(Ok(vec![provider("one", Status::Ready, &ids)]));
    person.click(&names::provider("one"));
    assert_eq!(person.order(&ids), ["c", "a", "b"]);
    person.click(&names::shown_model("b"));
    let show = |ids: &[&str]| {
        let ids = ids.iter().map(|id| (*id).into());
        ProviderChange::Show(ids.collect())
    };
    assert_eq!(person.changes(), [show(&["c", "b"])]);
    // Nothing moves under the mouse.
    assert!(person.says("Shown (2)"));
    assert_eq!(person.order(&ids), ["c", "a", "b"]);
    person.click(&names::PROVIDER_BACK);
    person.click(&names::provider("one"));
    assert_eq!(person.order(&ids), ["c", "b", "a"]);
    person.click(&names::RESET_SHOWN);
    assert_eq!(person.changes(), [show(&[])]);
    assert!(person.says("All models shown"));
    assert_eq!(person.order(&ids), ids);
    person.click(&names::UNDO_RESET);
    assert_eq!(person.changes(), [show(&["c", "b"])]);
    assert_eq!(person.order(&ids), ["c", "b", "a"]);
    // What can't be saved goes back.
    person.app.settings.refusal.set(Some("There is no room"));
    person.click(&names::shown_model("a"));
    assert!(person.says("Shown (2)"));
}

#[test]
fn models_stay_while_the_daemon_looks_again() {
    let mut person = Person::new();
    person.tell(Ok(vec![provider("one", Status::Ready, &["a", "b"])]));
    person.click(&names::provider("one"));
    person.tell(Ok(vec![provider("one", Status::Loading, &[])]));
    assert!(!person.says("Loading models..."));
    person.tell(Ok(vec![provider("one", Status::Ready, &[])]));
    assert!(person.says("No models detected"));
}

#[test]
fn a_search_finds_models_of_both_kinds() {
    let mut person = Person::new();
    person.choose(chosen(&["large-own"], &[]));
    person.tell(Ok(vec![provider(
        "one",
        Status::Ready,
        &["small", "large"],
    )]));
    person.click(&names::provider("one"));
    person.click(&names::MODEL_SEARCH);
    person.driver.type_text("larg");
    assert_eq!(person.order(&["small", "large"]), ["large"]);
    assert!(person.has(&names::remove_model("large-own")));
    person.driver.type_text("zz");
    assert!(person.says("No models match your search"));
    person.click(&names::CLEAR_MODEL_SEARCH);
    assert_eq!(person.order(&["small", "large"]), ["small", "large"]);
}

#[test]
fn a_person_adds_and_removes_models() {
    let mut person = Person::new();
    person.choose(chosen(&["own"], &[]));
    person.tell(Ok(vec![provider("one", Status::Ready, &["a"])]));
    person.click(&names::provider("one"));
    person.click(&names::ADD_MODEL);
    person.click(&names::MODEL_ID);
    // It is there already.
    person.driver.type_text("own");
    person.click(&names::SAVE_MODEL);
    person.driver.type_text("er ");
    person.app.settings.refusal.set(Some("There is no room"));
    person.click(&names::SAVE_MODEL);
    assert!(person.has(&names::MODEL_PROBLEM));
    person.click(&names::MODEL_ID);
    person.driver.press("enter");
    person.driver.wait(Duration::from_millis(400));
    assert_eq!(person.changes(), [ProviderChange::AddModel("owner".into())]);
    assert!(!person.has(&names::ADD_MODEL_SHEET));
    person.click(&names::remove_model("own"));
    assert_eq!(
        person.changes(),
        [ProviderChange::RemoveModel("own".into())]
    );
}

#[test]
fn a_provider_opens_over_a_list_of_models() {
    let mut person = Person::new();
    let screen = person.app.screen.clone();
    person.driver.update(|window, cx| {
        screen.update(cx, |screen, cx| {
            screen.show_provider("one".into(), window, cx);
        });
    });
    person.driver.wait(Duration::from_millis(400));
    let title = |person: &mut Person| {
        let sheet = person.driver.heard(&names::PROVIDER_SHEET);
        sheet.and_then(|sheet| sheet.label)
    };
    assert_eq!(title(&mut person).as_deref(), Some("one"));
    person.tell(Ok(vec![provider("one", Status::Ready, &["a", "b"])]));
    assert_eq!(title(&mut person).as_deref(), Some("My one"));
    // Its page is the same, but nothing leads back to the list of all.
    assert!(person.has(&names::PROVIDER_DETAIL));
    assert!(!person.has(&names::PROVIDER_BACK));
    // The settings behind it still show all of them.
    assert!(person.has(&names::PROVIDER_LIST));

    person.click(&names::ADD_MODEL);
    assert!(person.has(&names::ADD_MODEL_SHEET));
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));
    assert!(!person.has(&names::ADD_MODEL_SHEET));
    assert!(person.has(&names::PROVIDER_DETAIL));
    person.click(&names::PROVIDER_ON);
    assert_eq!(person.changes(), [ProviderChange::Turn(false)]);
    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(400));
    assert!(!person.has(&names::PROVIDER_SHEET));
}

/// The first setup shows the list. It is a window of its own here.
#[test]
fn the_setup_opens_a_provider_as_a_page_of_its_own() {
    for window in [WIDE, size(px(390.), px(844.))] {
        let mut person = Person::new();
        person.driver.resize(window);
        person.tell(Ok(vec![provider("one", Status::Ready, &["a", "b"])]));
        let screen = person.app.screen.clone();
        person.driver.update(|window, cx| {
            let list = screen.read(cx).providers_for_setup();
            let shell = window.root::<Shell>().flatten().expect("the shell");
            shell.update(cx, |shell, cx| shell.show_in_front(list, window, cx));
        });
        person.click(&names::provider("one"));
        person.driver.wait(Duration::from_secs(1));
        let sheet = person
            .driver
            .heard(&names::PROVIDER_SHEET)
            .expect("a sheet");
        assert_eq!(sheet.label.as_deref(), Some("My one"));
        assert!(!person.has(&SHEET_CLOSE));
        let back = person.driver.heard(&SHEET_BACK).expect("a way back");
        assert_eq!(back.label.as_deref(), Some("Back to providers"));
        if window == WIDE {
            let card = Name::new("provider-settings-sheet-card");
            let card = person.driver.find(&card).expect("a card");
            assert_eq!((card.size.width, card.size.height), (px(880.), px(640.)));
        }
        person.click(&SHEET_BACK);
        person.driver.wait(Duration::from_secs(1));
        assert!(!person.has(&names::PROVIDER_SHEET));
        assert!(person.has(&names::provider("one")));
    }
}
