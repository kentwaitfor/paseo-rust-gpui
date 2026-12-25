//! Agent profiles in the list of models and in the sheet.

use gpui::{Pixels, px};
use paseo_composer::controls::Controls;
use paseo_composer::profiles::{Glyph, Hue, Look, Profile, Seed};
use paseo_composer_view::{BoxEvent, ProfileAct, names};
use paseo_ui::names::Name;
use paseo_ui::pointer::Pointer;

use crate::support::*;

const WIDE: Pixels = px(1100.);

fn profile(id: &str, provider: &str, model: &str) -> Profile {
    Profile {
        id: id.into(),
        provider: provider.into(),
        model: model.into(),
        name: format!("Profile {id}"),
        summary: format!("{provider} · {model}"),
        look: Look {
            glyph: Some(Glyph::Rocket),
            hue: Some(Hue::Teal),
        },
    }
}

fn with(controls: Controls, profiles: Vec<Profile>) -> Controls {
    let mut controls = controls;
    controls.models.profiles = Some(profiles);
    controls
}

/// Two for the second model of the first provider, and one for its third.
fn profiles() -> Vec<Profile> {
    vec![
        profile("a", "one", "one-2"),
        profile("b", "one", "one-2"),
        profile("c", "one", "one-3"),
    ]
}

fn at_desk(controls: Controls) -> Try {
    let mut on = Try::open_in(WIDE, DESKTOP, Pointer::Mouse, controls);
    on.click(&names::MODEL);
    on
}

fn act(act: ProfileAct) -> BoxEvent {
    BoxEvent::Profile(act)
}

fn button(kind: &str, model: &str) -> Name {
    names::model_profile(kind, "one", model)
}

fn seed() -> Seed {
    Seed {
        provider: "one".into(),
        model: "one-1".into(),
        name: "one-1".into(),
    }
}

#[test]
fn the_rail_leads_to_the_profiles() {
    let mut on = at_desk(with(controls(), profiles()));
    let rail = on.at(&names::RAIL_PROFILES);
    let first = on.at(&names::provider("one"));
    // A line of 1 is between them, with 4 on both sides.
    assert_eq!(first[1] - rail[1], 36. + 9.);
    on.click(&names::RAIL_PROFILES);
    let row = on.at(&names::profile("a"));
    assert_eq!(on.at(&names::profile("b"))[1] - row[1], 36.);
    on.click(&names::profile("b"));
    assert_eq!(on.heard(), [act(ProfileAct::Apply("b".into()))]);
    assert!(!on.is_there(&names::MODEL_LIST));

    on.click(&names::MODEL);
    on.click(&names::RAIL_PROFILES);
    on.click(&names::EDIT_PROFILES);
    assert_eq!(on.heard(), [act(ProfileAct::EditAll)]);
    assert!(!on.is_there(&names::MODEL_LIST));
}

#[test]
fn without_profiles_there_is_a_way_to_the_first() {
    let mut on = at_desk(with(controls(), Vec::new()));
    on.press("left up enter");
    assert!(on.is_there(&names::CREATE_PROFILE));
    on.press("enter");
    assert_eq!(on.heard(), [act(ProfileAct::EditAll)]);
    // A daemon that knows none has nothing of it.
    let mut on = at_desk(controls());
    assert!(!on.is_there(&names::RAIL_PROFILES));
    assert!(!on.is_there(&button("model-create-profile", "one-1")));
}

#[test]
fn a_model_has_a_button_for_its_profiles() {
    let mut on = at_desk(with(controls(), profiles()));
    let row = on.at(&names::model("one", "one-1"));
    let create = button("model-create-profile", "one-1");
    let place = on.at(&create);
    let end = row[0] + row[2];
    assert_eq!(place, [end - 12. - 24., row[1] + 6., 24., 24.]);
    on.click(&create);
    let created = act(ProfileAct::Create(seed()));
    assert_eq!(
        on.heard(),
        [&picked("one", "one-1")[..], &[created]].concat()
    );
    assert!(!on.is_there(&names::MODEL_LIST));

    let label = |on: &mut Try, name| on.driver.heard(name).and_then(|heard| heard.label);
    on.click(&names::MODEL);
    let all = button("model-edit-profiles", "one-2");
    assert_eq!(label(&mut on, &all).as_deref(), Some("Edit profiles (2)"));
    on.click(&all);
    assert_eq!(on.heard(), [act(ProfileAct::EditAll)]);
    on.click(&names::MODEL);
    let one = button("model-edit-profile", "one-3");
    assert_eq!(label(&mut on, &one).as_deref(), Some("Edit Profile c"));
    on.click(&one);
    assert_eq!(on.heard(), [act(ProfileAct::Edit("c".into()))]);
}

#[test]
fn the_button_of_a_model_says_what_it_does() {
    let mut on = at_desk(with(controls(), profiles()));
    let create = button("model-create-profile", "one-1");
    let tooltip = Name::of(create.as_str(), "tooltip");
    on.driver.hover(&names::model("one", "one-1"));
    on.settle();
    assert!(!on.is_there(&tooltip));
    on.driver.hover(&create);
    on.settle();
    assert!(on.is_there(&tooltip));
}

#[test]
fn a_search_finds_profiles_above_models() {
    let mut on = at_desk(with(controls(), profiles()));
    on.driver.type_text("one-2");
    on.settle();
    let first = on.at(&names::profile("a"));
    let second = on.at(&names::profile("b"));
    let model = on.at(&names::model("one", "one-2"));
    assert_eq!(second[1] - first[1], 36.);
    // The heading of the models is between them.
    assert_eq!(model[1] - second[1], 36. + 32.);
    let list = on.at(&names::MODEL_ROWS);
    assert_eq!(first[1] - list[1], 32.);
    on.press("enter");
    assert_eq!(on.heard(), [act(ProfileAct::Apply("a".into()))]);
}

#[test]
fn profiles_are_above_the_models_of_the_only_provider() {
    let mut on = at_desk(with(alone(30), profiles()));
    assert!(!on.is_there(&names::MODEL_RAIL));
    let list = on.at(&names::MODEL_ROWS);
    assert_eq!(on.at(&names::profile("a"))[1] - list[1], 32.);
    let first = on.at(&names::model("one", "one-1"));
    assert_eq!(first[1] - list[1], 32. + 3. * 36. + 32.);
    // The arrows bring rows into view, and the heading with the first.
    on.press("up up up up");
    let fold = on.at(&names::model_fold("one"));
    assert_eq!(fold[1] + 36., list[1] + list[3]);
    assert!(!on.is_there(&names::profile("a")));
    on.press("down");
    assert_eq!(on.at(&names::profile("a"))[1] - list[1], 32.);
}

#[test]
fn the_sheet_has_the_profiles_in_a_card() {
    let mut on = Try::on_phone(with(controls(), profiles()));
    let header = on.at(&names::PROFILES_HEADER);
    let model = on.at(&names::SHEET_MODEL);
    assert_eq!([header[0], header[2], header[3]], [17., 356., 44.]);
    assert_eq!(model[1] - header[1], 44. + 1. + 12. + 1.);
    assert!(!on.is_there(&names::EDIT_PROFILES));
    on.click(&names::PROFILES_HEADER);
    let list = on.at(&names::PROFILES_LIST);
    assert_eq!((list[1] - header[1], list[3]), (45., 3. * 36. + 4.));
    on.click(&names::profile("c"));
    assert_eq!(on.heard(), [act(ProfileAct::Apply("c".into()))]);
    assert!(!on.is_there(&names::SHEET));

    on.click(&names::MODEL);
    on.click(&names::PROFILES_HEADER);
    on.click(&names::EDIT_PROFILES);
    assert_eq!(on.heard(), [act(ProfileAct::EditAll)]);
    assert!(!on.is_there(&names::SHEET));
}

#[test]
fn many_profiles_scroll_in_their_card() {
    let many = (0..20).map(|at| profile(&at.to_string(), "one", "one-1"));
    let mut on = Try::on_phone(with(controls(), many.collect()));
    on.click(&names::PROFILES_HEADER);
    assert_eq!(on.at(&names::PROFILES_LIST)[3], 220.);
    let mut on = Try::on_phone(with(controls(), Vec::new()));
    on.click(&names::PROFILES_HEADER);
    assert_eq!(on.at(&names::PROFILES_LIST)[3], 40.);
    on.click(&names::CREATE_PROFILE);
    assert_eq!(on.heard(), [act(ProfileAct::EditAll)]);
}

#[test]
fn a_finger_makes_a_profile_in_the_sheet() {
    let mut on = Try::on_phone(with(controls(), Vec::new()));
    on.click(&names::SHEET_MODEL);
    on.click(&button("model-create-profile", "one-1"));
    let created = act(ProfileAct::Create(seed()));
    assert_eq!(
        on.heard(),
        [&picked("one", "one-1")[..], &[created]].concat()
    );
    assert!(!on.is_there(&names::SHEET));

    let mut on = Try::on_phone(with(controls(), profiles()));
    on.click(&names::SHEET_MODEL);
    on.click(&names::STACK_SEARCH);
    on.driver.type_text("Profile c");
    on.settle();
    on.click(&names::profile("c"));
    assert_eq!(on.heard(), [act(ProfileAct::Apply("c".into()))]);
}

/// The app has no place yet where profiles are edited. They can be picked and made all the same.
#[test]
fn nothing_leads_to_an_editor_that_is_not_there() {
    let without = |controls, profiles| {
        let mut controls = with(controls, profiles);
        controls.models.can_edit_profiles = false;
        controls
    };
    let mut on = at_desk(without(controls(), profiles()));
    assert!(on.is_there(&button("model-create-profile", "one-1")));
    assert!(!on.is_there(&button("model-edit-profiles", "one-2")));
    assert!(!on.is_there(&button("model-edit-profile", "one-3")));
    on.click(&names::RAIL_PROFILES);
    assert!(on.is_there(&names::profile("a")));
    assert!(!on.is_there(&names::EDIT_PROFILES));

    let mut on = at_desk(without(controls(), Vec::new()));
    assert!(!on.is_there(&names::RAIL_PROFILES));
    assert!(on.is_there(&button("model-create-profile", "one-1")));

    let mut on = Try::on_phone(without(controls(), profiles()));
    on.click(&names::PROFILES_HEADER);
    assert!(on.is_there(&names::profile("a")));
    assert!(!on.is_there(&names::EDIT_PROFILES));
    let mut on = Try::on_phone(without(controls(), Vec::new()));
    assert!(!on.is_there(&names::PROFILES_HEADER));
}
