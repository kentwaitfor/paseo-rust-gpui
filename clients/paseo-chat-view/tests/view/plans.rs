//! The plan of an agent, after somebody or something decided about it.

use paseo_chat::Display;

use super::*;

const PLAN: i64 = 5;

fn planned(status: ToolStatus, approved: Option<bool>) -> Feed {
    let detail = json!({ "type": "plan", "text": "First, look." });
    let mut row = call(PLAN, 2, "plan_approval", status, detail);
    if let Content::ToolCall(call) = &mut row.content {
        call.metadata = approved.map(|approved| {
            let known = json!({ "approved": approved });
            serde_json::from_value(known).expect("what is known of it")
        });
    }
    let mut feed = feed(vec![prompt(4, 2, "Plan it"), row, reply(9, 2, "Done.")]);
    feed.shows.display = Display::Full;
    feed
}

/// Its height, and whether its text is there.
fn card(chat: &mut Chat) -> (Pixels, bool) {
    let height = chat.place(&row_name(names::plan, PLAN)).size.height;
    (height, height > px(60.))
}

#[test]
fn a_plan_has_a_card_that_says_what_became_of_it() {
    for window in [DESKTOP, PHONE] {
        for (status, approved, is_open) in [
            (ToolStatus::Completed, Some(true), true),
            (ToolStatus::Completed, None, true),
            (ToolStatus::Completed, Some(false), false),
            (ToolStatus::Canceled, None, false),
        ] {
            let mut chat = Chat::open(window, planned(status, approved));
            assert!(!chat.has(&row_name(names::call, PLAN)));
            assert_eq!(card(&mut chat).1, is_open);
            let toggle = names::toggle(&row_name(names::plan, PLAN));
            chat.driver.click(&toggle);
            chat.settle();
            assert_eq!(card(&mut chat).1, !is_open);
        }
    }
}

#[test]
fn a_new_decision_shows_the_plan_as_at_first() {
    let mut chat = Chat::open(DESKTOP, planned(ToolStatus::Completed, None));
    chat.driver
        .click(&names::toggle(&row_name(names::plan, PLAN)));
    chat.settle();
    assert!(!card(&mut chat).1);
    chat.show(planned(ToolStatus::Completed, Some(true)));
    chat.settle();
    assert!(card(&mut chat).1);
}
