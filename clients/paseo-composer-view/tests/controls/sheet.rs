//! All controls in the sheet of a narrow window.

use std::time::Duration;

use gpui::{point, px};
use paseo_client::directory::Choice;
use paseo_composer::controls::Level;
use paseo_composer_view::{BoxEvent, names};
use paseo_ui::names::{Name, SHEET_BACK, SHEET_CLOSE};
use paseo_ui::pointer::Pointer;

use crate::support::*;

#[test]
fn the_first_page_has_all_from_the_model_to_the_mode() {
    let mut on = Try::on_phone(controls());
    assert_eq!(on.title(), "Agent settings");
    assert!(!on.is_there(&SHEET_BACK));
    let label = on.driver.heard(&names::SHEET_MODEL).unwrap().label;
    assert_eq!(label.as_deref(), Some("Select model (one/one-1)"));
    let parts = [
        names::SHEET_MODEL,
        names::SHEET_THINKING,
        names::option("speed"),
        names::option("length"),
        names::option("fast"),
        names::option("branch"),
        names::mode("m1"),
        names::mode("m3"),
    ];
    let places = parts.map(|name| on.at(&name));
    assert!(
        places.is_sorted_by(|one, next| one[1] < next[1]),
        "{places:?}"
    );
    // The first card is 16 from the sides, and 8 below the header.
    let [x, y, width, height] = places[0];
    assert_eq!((x, width, height), (17., 356., 44.));
    let top = on.at(&CARD)[1];
    assert!((y - (top + 24. + 65. + 8. + 1.)).abs() < 0.5, "{y} {top}");
}

#[test]
fn what_is_on_the_first_page_is_chosen_there() {
    let mut on = Try::on_phone(controls());
    on.click(&part(&names::option("speed"), "flex"));
    on.click(&part(&names::option("length"), "short"));
    on.click(&names::option("fast"));
    let expected = [
        option("speed", "flex"),
        option("length", "short"),
        BoxEvent::Choose(Choice::Option("fast".into(), true.into())),
    ];
    assert_eq!(on.heard(), expected);
    let level = on.at(&part(&names::SHEET_THINKING, "high"));
    let place = point(px(level[0] + level[2] / 2.), px(level[1] + 10.));
    on.driver.click_at(place);
    let high = BoxEvent::Choose(Choice::Thinking("high".into()));
    assert_eq!(on.heard(), [high]);
    on.settle();
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn a_mode_is_chosen_from_the_end_of_the_page() {
    let mut without = controls();
    without.options.clear();
    let mut on = Try::on_phone(without);
    on.click(&names::mode("m2"));
    let mode = BoxEvent::Choose(Choice::Mode("m2".into()));
    assert_eq!(on.heard(), [mode]);
    assert!(on.is_there(&names::SHEET_HOME));
}

#[test]
fn a_long_list_has_a_page_and_leads_back() {
    let mut on = Try::on_phone(controls());
    let mut few = controls();
    few.options.drain(..3);
    on.show(few);
    on.click(&names::option("branch"));
    assert_eq!(on.title(), "branch");
    assert!(!on.is_there(&names::PICKS_SEARCH));
    on.click(&SHEET_BACK);
    assert_eq!(on.title(), "Agent settings");
    on.click(&names::option("branch"));
    on.click(&part(&names::option("branch"), "b"));
    assert_eq!(on.heard(), [option("branch", "b")]);
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn many_modes_can_be_searched() {
    let mut many = controls();
    many.options.clear();
    many.modes = modes(12);
    let mut on = Try::on_phone(many);
    on.click(&names::MODE_CARD);
    assert_eq!(on.title(), "Mode");
    // A phone shows its keyboard only when somebody asks for it.
    assert!(!on.driver.has_focus(&names::PICKS_SEARCH));
    on.click(&names::PICKS_SEARCH);
    on.driver.type_text("MODE 1");
    on.settle();
    assert!(on.is_there(&names::mode("m12")));
    assert!(!on.is_there(&names::mode("m2")));
    on.click(&part(&names::PICKS_SEARCH, "clear"));
    assert!(on.is_there(&names::mode("m2")));
}

#[test]
fn one_provider_is_open_at_a_time() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    assert_eq!(on.title(), "Model");
    let open = names::open_provider("one");
    let [x, _, width, height] = on.at(&open);
    assert_eq!([x, width, height], [17., 356., 44.]);
    assert_eq!(on.at(&names::STACK_ROWS)[3], 220.);
    let next = on.at(&names::provider("two"))[1];
    assert!((next - on.at(&open)[1] - 44. - 220. - 11.).abs() < 0.5);
    on.click(&names::provider("two"));
    assert!(on.is_there(&names::provider("one")));
    on.click(&names::open_provider("two"));
    assert!(!on.is_there(&names::STACK_ROWS));
    on.click(&names::provider("three"));
    on.click(&names::MODELS_RETRY);
    assert_eq!(on.heard(), [BoxEvent::RetryProvider("three".into())]);
    on.click(&names::provider("two"));
    on.click(&names::model("two", "two-2"));
    assert_eq!(on.heard(), picked("two", "two-2"));
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn the_chosen_model_is_in_view() {
    let mut chosen = controls();
    chosen.models.model = "one-15".into();
    let mut on = Try::on_phone(chosen);
    on.click(&names::SHEET_MODEL);
    let list = on.at(&names::STACK_ROWS);
    let row = on.at(&names::model("one", "one-15"));
    assert!(row[1] >= list[1] && row[1] + row[3] <= list[1] + list[3]);
}

#[test]
fn a_finger_scrolls_the_open_list_and_not_the_sheet() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    let (top, first) = (on.at(&CARD)[1], names::model("one", "one-1"));
    let row = on.at(&first);
    let from = point(px(200.), px(row[1] + 100.));
    let every = Duration::from_millis(16);
    on.driver.touch(from, &[(0., -30.); 3], every);
    on.driver.wait(every);
    on.driver.lift(true);
    on.settle();
    assert_eq!(on.at(&CARD)[1], top);
    let now = on.driver.find(&first);
    assert!(now.is_none_or(|now| now.top() < px(row[1] - 40.)));
    // Beside the list it moves the sheet.
    let two = on.at(&names::provider("two"));
    let from = point(px(200.), px(two[1] + 20.));
    on.driver.touch(from, &[(0., -30.); 4], every);
    on.driver.wait(every);
    on.driver.lift(false);
    on.settle();
    assert!(on.at(&CARD)[1] < top - 40.);
}

#[test]
fn a_finger_drags_the_slider_in_the_sheet() {
    let mut on = Try::on_phone(controls());
    let thumb = on.at(&part(&names::SHEET_THINKING, "thumb"));
    let from = point(px(thumb[0] + thumb[2] / 2.), px(thumb[1] + thumb[3] / 2.));
    let every = Duration::from_millis(16);
    on.driver.touch(from, &[(30., 0.); 5], every);
    on.driver.wait(every);
    on.driver.lift(false);
    on.settle();
    let high = BoxEvent::Choose(Choice::Thinking("high".into()));
    assert_eq!(on.heard(), [high]);
}

#[test]
fn models_that_are_alone_fill_the_page() {
    let mut on = Try::on_phone(alone(3));
    on.click(&names::SHEET_MODEL);
    let page = on.at(&names::STACK);
    // The card is only as high as its three rows and the fold, with 4 below them.
    let row = on.at(&names::model("one", "one-1"));
    let fold = on.at(&names::model_fold("one"));
    assert!(!on.is_there(&names::model("one", "one-3")));
    assert!(row[1] - page[1] < 60. && fold[1] + 36. < page[1] + page[3]);
    // Many scroll in the page.
    let mut on = Try::on_phone(alone(40));
    on.click(&names::SHEET_MODEL);
    let page = on.at(&names::STACK);
    let end = on.at(&names::model("one", "one-1"));
    let rows = (page[3] / end[3]) as usize;
    assert!(on.is_there(&names::model("one", &format!("one-{}", rows - 2))));
    assert!(!on.is_there(&names::model("one", "one-39")));
}

#[test]
fn a_search_goes_through_all_models() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    on.click(&names::STACK_SEARCH);
    on.driver.type_text("two");
    on.settle();
    assert!(on.is_there(&names::FOUND));
    assert!(on.is_there(&names::model("two", "two-3")));
    on.driver.type_text("zzz");
    on.settle();
    assert!(on.is_there(&names::NO_MODELS_FOUND));
}

#[test]
fn a_wide_window_has_a_dialog_for_the_keyboard() {
    let mut on = Try::open(DESKTOP, Pointer::Mouse, controls());
    on.click(&names::TEXT);
    on.press(MODELS_KEY);
    // 80 % of what is left between the margins.
    let card = on.at(&CARD);
    assert_eq!([card[0], card[2]], [340., 520.]);
    assert!((card[3] - 681.6).abs() < 0.5, "{}", card[3]);
    on.click(&names::SHEET_MODEL);
    assert!(on.driver.has_focus(&names::STACK_SEARCH));
    assert_eq!(on.at(&CARD)[3], card[3]);
    on.press("down enter");
    assert_eq!(on.heard(), picked("one", "one-2"));
    assert_eq!(on.title(), "Agent settings");
    // Escape takes back one thing at a time.
    on.click(&names::SHEET_MODEL);
    on.driver.type_text("two");
    on.settle();
    on.press("escape");
    assert!(on.is_there(&names::STACK));
    on.press("escape");
    assert_eq!(on.title(), "Agent settings");
    on.press("escape");
    assert!(!on.is_there(&names::SHEET));
    assert!(on.driver.has_focus(&names::TEXT));
    // The key that opens it closes it, wherever the keyboard is.
    for go in [None, Some(names::SHEET_MODEL)] {
        on.press(MODELS_KEY);
        if let Some(go) = go {
            on.click(&go);
        }
        on.press(MODELS_KEY);
        assert!(!on.is_there(&names::SHEET));
    }
}

#[test]
fn it_shows_what_changes_and_starts_anew() {
    let mut on = Try::on_phone(controls());
    on.click(&names::SHEET_MODEL);
    let mut next = controls();
    next.models.providers.push(ready("four", 2));
    on.show(next);
    assert!(on.is_there(&names::provider("four")));
    on.click(&SHEET_CLOSE);
    assert!(!on.is_there(&names::SHEET));
    on.click(&names::MODEL);
    assert_eq!(on.title(), "Agent settings");
}

#[test]
fn a_box_in_a_narrow_area_folds_its_controls() {
    // With what is beside it, the area is 500 wide from here on.
    for (width, folds) in [(467., true), (468., false)] {
        let mut on = Try::open_in(px(width), DESKTOP, Pointer::Mouse, controls());
        assert_eq!(on.is_there(&names::MODE), !folds, "at {width}");
        on.click(&names::MODEL);
        assert_eq!(on.is_there(&names::SHEET), folds, "at {width}");
    }
}

/// Wide enough for all but the options.
fn with_gathered() -> Try {
    let mut on = Try::open_in(px(560.), DESKTOP, Pointer::Mouse, controls());
    on.click(&names::OPTIONS);
    on
}

/// The place of a choice in the list of an option.
fn choice(option: &str, at: usize) -> Name {
    let list = Name::of(names::OPTION_CHOICES.as_str(), option);
    Name::of(list.as_str(), format!("option-{at}"))
}

#[test]
fn options_without_room_are_in_a_dialog() {
    let mut on = with_gathered();
    let sheet = on.driver.heard(&names::GATHERED).expect("it is open");
    assert_eq!(sheet.label.as_deref(), Some("Features"));
    let [x, y, width, height] = on.at(&names::option("fast"));
    assert_eq!([width, height], [478., 44.]);
    let below = on.at(&names::option("speed"));
    assert_eq!([below[0], below[1]], [x, y + 60.]);
    // One that is on or off has a list too.
    on.click(&names::option("fast"));
    let list = on.at(&choice("fast", 0));
    assert_eq!([list[0], list[2]], [x + 1., 476.]);
    on.click(&choice("fast", 0));
    on.click(&names::option("branch"));
    on.click(&choice("branch", 2));
    let heard = on.heard();
    let choose = |key: &str, value| BoxEvent::Choose(Choice::Option(key.into(), value));
    assert!(heard.contains(&choose("fast", true.into())));
    assert!(heard.contains(&choose("branch", "c".to_owned().into())));
    assert!(on.is_there(&names::GATHERED));
}

#[test]
fn escape_closes_the_list_of_an_option_first() {
    let mut on = with_gathered();
    on.click(&names::option("speed"));
    on.press("escape");
    assert!(!on.is_there(&choice("speed", 0)));
    assert!(on.is_there(&names::GATHERED));
    on.press("escape");
    assert!(!on.is_there(&names::GATHERED));
    assert!(on.driver.update(|_, cx| on.own.read(cx).is_focused()));
}

#[test]
fn gathered_options_show_what_changes() {
    let mut on = with_gathered();
    let mut fewer = controls();
    fewer.options.truncate(1);
    on.show(fewer.clone());
    assert!(on.is_there(&names::option("fast")));
    assert!(!on.is_there(&names::option("speed")));
    fewer.options.clear();
    on.show(fewer);
    assert!(!on.is_there(&names::GATHERED));
}

#[test]
fn a_level_with_a_long_name_is_chosen_from_a_list() {
    let mut own = controls();
    own.chosen.levels[2] = Level {
        id: "own".into(),
        label: "Think for quite a while".into(),
    };
    let mut on = Try::on_phone(own);
    let list = names::SHEET_THINKING;
    let own = Name::of(list.as_str(), "own");
    let [card, row] = [on.at(&list), on.at(&own)];
    assert_eq!([row[0], row[2], row[3]], [card[0] + 1., card[2] - 2., 44.]);
    on.click(&own);
    let chosen = BoxEvent::Choose(Choice::Thinking("own".into()));
    assert_eq!(on.heard(), [chosen]);
}
