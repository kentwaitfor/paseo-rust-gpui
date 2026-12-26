//! The page with the agent profiles, used as a person would.

mod sample;

use gpui::point;
use gpui::px;
use paseo_composer_view::names as models;
use paseo_profiles_view::names;
use paseo_ui::question::{NO, QUESTION, YES};
use paseo_ui::reorder::row_name;
use paseo_ui::toast;

use sample::{DESK, NARROW, PHONE, Try, WIDE, three};

#[test]
fn without_profiles_it_offers_to_add_one() {
    let mut on = Try::open(DESK, Vec::new());
    assert!(on.sees(&names::EMPTY) && !on.sees(&names::SEARCH));
    on.click(&names::EMPTY_ADD);
    assert_eq!(on.label(&names::LOOK), "Icon (Default)");
    assert!(on.sees(&names::DRAWER) && !on.sees(&names::PREVIOUS));
    // It is not complete.
    on.click(&names::SAVE);
    assert!(on.kept.names().is_empty() && on.sees(&names::DRAWER));

    on.click(&names::MODEL);
    on.click(&models::model("claude", "opus"));
    assert_eq!(on.label(&names::MODEL), "Model (Opus 5)");
    on.write(&names::NAME, " for screens");
    on.click(&names::SAVE);
    assert!(!on.sees(&names::DRAWER));
    let kept = on.kept.profiles();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].id, "new-1");
    assert_eq!(kept[0].name, "Opus 5 for screens");
    assert_eq!(kept[0].mode_id.as_deref(), Some("plan"));
    assert!(on.sees(&names::row("new-1")));
}

#[test]
fn a_profile_can_be_changed_in_all_its_parts() {
    let mut on = Try::open(WIDE, three());
    on.click(&names::press("Two"));
    on.click(&names::LOOK);
    on.click(&names::color("teal"));
    assert!(on.sees(&names::LOOK_PICKER), "the user still chooses");
    on.click(&names::glyph("rocket"));
    assert!(!on.sees(&names::LOOK_PICKER));
    assert_eq!(on.label(&names::LOOK), "Icon (Teal)");
    on.click(&names::MODE);
    on.click(&names::mode("accept-edits"));
    on.click(&names::level("low"));
    on.write(&names::PROMPT, "Be short");
    on.write(&names::NOTES, "For small things");
    on.click(&names::option_control("fast_mode"));
    assert!(on.is_changed());
    on.click(&names::SAVE);
    let kept = &on.kept.profiles()[1];
    assert_eq!(kept.id, "Two");
    assert_eq!(kept.icon.as_deref(), Some("rocket"));
    assert_eq!(kept.color.as_deref(), Some("teal"));
    assert_eq!(kept.mode_id.as_deref(), Some("accept-edits"));
    assert_eq!(kept.thinking_option_id.as_deref(), Some("low"));
    assert_eq!(kept.system_prompt.as_deref(), Some("Be short"));
    assert_eq!(kept.notes.as_deref(), Some("For small things"));
    let options = kept.options.as_ref().unwrap();
    assert_eq!(options["fast_mode"], serde_json::json!(true));
    assert!(!on.sees(&names::DRAWER));
}

#[test]
fn a_failure_is_told_and_the_form_stays() {
    let mut on = Try::open(DESK, three());
    on.click(&names::press("One"));
    on.write(&names::NAME, "!");
    on.kept.fails.set(true);
    on.click(&names::SAVE);
    assert!(on.sees(&names::PROBLEM) && on.is_changed());
    on.kept.fails.set(false);
    on.click(&names::SAVE);
    assert!(!on.sees(&names::DRAWER));
    assert_eq!(on.kept.names(), ["One!", "Two", "Three"]);

    on.kept.fails.set(true);
    on.driver.hover(&names::row("Two"));
    on.click(&names::menu("Two"));
    on.click(&names::entry("move-up", "Two"));
    assert!(on.sees(&toast::TOAST));
    assert_eq!(on.kept.names(), ["One!", "Two", "Three"]);
}

#[test]
fn what_was_written_is_not_lost_without_a_question() {
    let mut on = Try::open(WIDE, three());
    on.click(&names::press("Two"));
    assert_eq!(on.label(&names::PREVIOUS), "Previous profile");
    on.click(&names::NEXT);
    on.write(&names::NAME, "!");
    on.click(&names::PREVIOUS);
    on.click(&NO);
    assert!(on.is_changed());
    on.click(&names::press("One"));
    on.click(&YES);
    assert!(!on.is_changed());
    // It is the first one.
    on.click(&names::PREVIOUS);
    on.click(&names::NEXT);
    on.write(&names::NAME, "?");
    on.click(&names::SAVE);
    assert_eq!(on.kept.names(), ["One", "Two?", "Three"]);
}

#[test]
fn escape_closes_the_drawer() {
    for size in [DESK, WIDE] {
        let mut on = Try::open(size, three());
        on.click(&names::press("One"));
        on.press("escape");
        assert!(!on.sees(&names::DRAWER));
        on.click(&names::press("One"));
        on.write(&names::NAME, "!");
        on.press("escape");
        assert!(on.sees(&QUESTION) && on.sees(&names::DRAWER));
        on.click(&YES);
        assert!(!on.sees(&names::DRAWER));
    }
}

#[test]
fn a_press_beside_the_drawer_closes_it() {
    let mut on = Try::open(DESK, three());
    on.click(&names::press("One"));
    assert!(on.sees(&names::DRAWER));
    on.driver.click_at(point(px(100.), px(500.)));
    on.settle();
    assert!(!on.sees(&names::DRAWER));
}

#[test]
fn the_menu_of_a_row_does_what_it_says() {
    let mut on = Try::open(DESK, three());
    let choose = |on: &mut Try, what, id: &str| {
        on.driver.hover(&names::row(id));
        on.click(&names::menu(id));
        on.click(&names::entry(what, id));
    };
    on.driver.hover(&names::row("One"));
    on.click(&names::menu("One"));
    assert!(!on.sees(&names::entry("move-up", "One")));
    assert!(on.sees(&names::entry("move-down", "One")));
    on.press("escape");
    choose(&mut on, "move-down", "One");
    assert_eq!(on.kept.names(), ["Two", "One", "Three"]);
    choose(&mut on, "move-top", "Three");
    assert_eq!(on.kept.names(), ["Three", "Two", "One"]);
    choose(&mut on, "duplicate", "Two");
    assert_eq!(on.kept.names(), ["Three", "Two", "Two (copy)", "One"]);
    assert!(on.sees(&names::DRAWER), "the copy is open");
    on.press("escape");
    choose(&mut on, "remove", "Two");
    on.click(&NO);
    assert_eq!(on.kept.names().len(), 4);
    choose(&mut on, "remove", "Two");
    on.click(&YES);
    assert_eq!(on.kept.names(), ["Three", "Two (copy)", "One"]);
    choose(&mut on, "edit", "One");
    assert!(on.sees(&names::DRAWER));
    on.click(&names::MORE);
    on.click(&names::DRAWER_REMOVE);
    on.click(&YES);
    assert!(!on.sees(&names::DRAWER));
    assert_eq!(on.kept.names(), ["Three", "Two (copy)"]);
}

#[test]
fn a_mouse_brings_rows_into_another_order() {
    let mut on = Try::open(DESK, three());
    let height = on.driver.find(&names::row("One")).unwrap().size.height;
    #[allow(clippy::cast_possible_truncation)]
    let two = (f32::from(height) * 2.) as i16;
    on.driver.drag_down(&names::press("One"), two);
    on.settle();
    assert_eq!(on.kept.names(), ["Two", "Three", "One"]);
    assert!(!on.sees(&names::DRAWER), "the end of a drag is no click");
    let top = |on: &mut Try, id| on.driver.find(&names::row(id)).unwrap().top();
    assert!(top(&mut on, "Two") < top(&mut on, "Three"));
    assert!(top(&mut on, "Three") < top(&mut on, "One"));
    // It has not moved enough to change something.
    on.driver.drag_down(&names::press("Two"), 10);
    on.settle();
    assert_eq!(on.kept.names(), ["Two", "Three", "One"]);
    on.click(&names::press("Two"));
    assert!(on.sees(&names::DRAWER));
}

#[test]
fn the_keyboard_brings_rows_into_another_order_too() {
    let mut on = Try::open(DESK, three());
    let row = row_name("One");
    for _ in 0..20 {
        if on.driver.has_focus(&row) {
            break;
        }
        on.driver.press("tab");
    }
    assert!(on.driver.has_focus(&row));
    on.driver.press("space");
    on.driver.press("down");
    assert_eq!(on.kept.names(), ["One", "Two", "Three"], "it still has it");
    on.driver.press("space");
    on.settle();
    assert_eq!(on.kept.names(), ["Two", "One", "Three"]);
    // What is in the row does what it does otherwise.
    on.driver.press("tab");
    assert!(on.driver.has_focus(&names::press("One")));
    on.driver.press("enter");
    assert!(on.sees(&names::DRAWER));
}

#[test]
fn a_search_shows_only_what_it_finds() {
    let mut on = Try::open(DESK, three());
    on.write(&names::SEARCH, "gpt");
    assert!(on.sees(&names::row("Three")) && !on.sees(&names::row("One")));
    assert!(
        !on.sees(&names::grip("Three")),
        "there is no order to change"
    );
    on.write(&names::SEARCH, "!");
    assert!(on.sees(&names::NO_MATCHES));
    on.click(&names::SEARCH_CLEAR);
    assert!(on.sees(&names::row("One")) && on.sees(&names::grip("One")));
}

#[test]
fn without_room_for_the_drawer_the_form_is_in_a_sheet() {
    for size in [NARROW, PHONE] {
        let mut on = Try::open(size, three());
        on.click(&names::press("One"));
        assert!(on.sees(&names::SHEET) && !on.sees(&names::DRAWER));
        assert!(on.sees(&names::PROMPT) && !on.sees(&names::CUSTOMIZE));
        on.write(&names::NAME, "!");
        on.click(&names::CANCEL);
        on.click(&NO);
        assert!(on.sees(&names::SHEET) && on.is_changed());
        on.click(&names::SAVE);
        assert!(!on.sees(&names::SHEET));
        assert_eq!(on.kept.names(), ["One!", "Two", "Three"]);
        on.click(&names::press("Two"));
        on.click(&names::SHEET_REMOVE);
        on.click(&YES);
        assert!(!on.sees(&names::SHEET));
        assert_eq!(on.kept.names(), ["One!", "Three"]);
    }
}

#[test]
fn a_new_profile_in_a_sheet_folds_what_is_less_important() {
    let mut on = Try::open(NARROW, three());
    on.click(&names::ADD_ROW);
    assert!(on.sees(&names::CUSTOMIZE_TOGGLE) && !on.sees(&names::PROMPT));
    on.click(&names::CUSTOMIZE_TOGGLE);
    assert!(on.sees(&names::PROMPT));
    on.press("escape");
    assert!(!on.sees(&names::SHEET));
}

#[test]
fn what_was_written_stays_when_the_window_changes() {
    let mut on = Try::open(DESK, three());
    on.click(&names::press("One"));
    on.write(&names::NAME, "!");
    on.driver.resize(NARROW);
    on.settle();
    assert!(on.sees(&names::SHEET) && !on.sees(&names::DRAWER));
    on.driver.resize(DESK);
    on.settle();
    assert!(!on.sees(&names::SHEET) && on.sees(&names::DRAWER));
    assert!(on.is_changed());
    on.click(&names::SAVE);
    assert_eq!(on.kept.names()[0], "One!");
}

#[test]
fn a_profile_that_is_gone_closes_its_form() {
    let mut on = Try::open(DESK, three());
    on.click(&names::press("One"));
    assert!(on.sees(&names::DRAWER));
    on.kept.config.borrow_mut().agent_profiles = Some(three().split_off(1));
    on.settle();
    assert!(!on.sees(&names::DRAWER) && !on.is_changed());
}

#[test]
fn return_leaves_the_name() {
    for size in [DESK, WIDE] {
        let mut on = Try::open(size, three());
        on.click(&names::press("Two"));
        on.click(&names::NAME);
        assert!(on.driver.has_focus(&names::NAME));
        on.press("enter");
        assert!(!on.driver.has_focus(&names::NAME));
        // The keyboard still reaches the drawer.
        on.press("escape");
        assert!(!on.sees(&names::DRAWER));
    }
}
