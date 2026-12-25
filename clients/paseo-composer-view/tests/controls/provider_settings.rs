//! The way from the models of a provider to its settings, which open over them.

use gpui::prelude::*;
use gpui::{Context, EventEmitter, SharedString, Window, div, px};
use paseo_composer::controls::Controls;
use paseo_composer_view::names;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Name;
use paseo_ui::pointer::Pointer;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::shell::{ProviderWanted, Shell};

use crate::support::*;

const SETTINGS: Name = Name::new("settings");

struct Settings(String);

impl EventEmitter<Done> for Settings {}

impl Filling for Settings {
    fn title(&self) -> SharedString {
        self.0.clone().into()
    }

    fn body(&mut self, _: Sizing, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Try {
    /// Something opens the settings, as the app does.
    fn with_settings(mut self) -> Self {
        self.driver.update(|window, cx| {
            let shell = window.root::<Shell>().flatten().expect("the shell");
            let open = |shell: gpui::Entity<Shell>,
                        wanted: &ProviderWanted,
                        window: &mut Window,
                        cx: &mut gpui::App| {
                let settings = cx.new(|_| Settings(wanted.0.clone()));
                shell.update(cx, |shell, cx| {
                    shell.open_sheet(SETTINGS, settings, window, cx);
                });
            };
            window.subscribe(&shell, cx, open).detach();
        });
        self
    }

    fn settings(&mut self) -> Option<String> {
        self.driver.heard(&SETTINGS)?.label
    }
}

fn alone() -> Controls {
    let mut controls = controls();
    controls.models.providers.truncate(1);
    controls
}

#[test]
fn the_list_stays_below_the_settings_of_a_provider() {
    for (controls, id) in [(controls(), "one"), (alone(), "one")] {
        let mut on = Try::open_in(px(800.), DESKTOP, Pointer::Mouse, controls).with_settings();
        on.click(&names::MODEL);
        on.click(&names::provider_settings(id));
        assert_eq!(on.settings().as_deref(), Some(id));
        on.press("escape");
        assert_eq!(on.settings(), None);
        assert!(on.is_there(&names::MODEL_LIST));
        on.press("escape");
        assert!(!on.is_there(&names::MODEL_LIST));
        assert_eq!(on.heard(), []);
    }
}

#[test]
fn a_provider_that_failed_has_settings_too() {
    let mut on = Try::open_in(px(800.), DESKTOP, Pointer::Mouse, controls()).with_settings();
    on.click(&names::MODEL);
    on.click(&names::provider("three"));
    on.click(&names::provider_settings("three"));
    assert_eq!(on.settings().as_deref(), Some("three"));
}

#[test]
fn a_search_leads_to_no_settings() {
    let mut on = Try::open_in(px(800.), DESKTOP, Pointer::Mouse, controls()).with_settings();
    on.click(&names::MODEL);
    on.driver.type_text("one");
    on.settle();
    assert!(!on.is_there(&names::provider_settings("one")));
}

#[test]
fn on_a_phone_only_the_open_provider_has_the_button() {
    let mut on = Try::on_phone(controls()).with_settings();
    on.click(&names::SHEET_MODEL);
    assert!(!on.is_there(&names::provider_settings("two")));
    on.click(&names::provider_settings("one"));
    assert_eq!(on.settings().as_deref(), Some("one"));
    on.press("escape");
    assert_eq!(on.settings(), None);
    // The page with the models is still open, and so is the provider.
    assert!(on.is_there(&names::open_provider("one")));

    let mut on = Try::on_phone(alone()).with_settings();
    on.click(&names::SHEET_MODEL);
    on.click(&names::provider_settings("one"));
    assert_eq!(on.settings().as_deref(), Some("one"));
}
