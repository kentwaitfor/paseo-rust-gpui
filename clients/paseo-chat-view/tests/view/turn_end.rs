//! What stands below a turn while it runs and after it, from browser tests of the original, `agent-turn-end.spec.ts`.

use super::*;

const TURN: i64 = 9;

/// A chat whose last turn has these rows after its prompt.
fn last_turn(rows: &[Row]) -> Feed {
    let mut all = turns(1..TURN);
    all.push(prompt(18, TURN, "Go on"));
    all.extend_from_slice(rows);
    feed(all)
}

fn end(chat: &mut Chat, at: i64) -> Bounds<Pixels> {
    chat.place(&names::footer(&format!("row-{at}")))
}

#[test]
fn nothing_moves_when_a_turn_ends() {
    let call = |at| shell(at, TURN, "ls", "a");
    let turns = [
        (vec![reply(19, TURN, "All is well.")], 19),
        (vec![call(19), call(20)], 20),
    ];
    for (rows, last) in turns {
        let mut over = last_turn(&rows);
        // Its calls would fold otherwise, and that is another movement.
        over.shows.display = paseo_chat::Display::Full;
        let mut chat = Chat::open(DESKTOP, working(over.clone(), TURN, RUNS));
        let running = chat.place(&names::WORKING);
        let prompt = chat.place(&names::prompt("row-18"));
        chat.show(over);
        assert_eq!(end(&mut chat, last), running);
        assert_eq!(chat.place(&names::prompt("row-18")), prompt);
        assert!(!chat.has(&names::WORKING));
    }
}

#[test]
fn all_ends_of_turns_are_in_one_column() {
    let wide = size(px(1600.), px(1000.));
    let over = last_turn(&[reply(19, TURN, "All is well.")]);
    let mut chat = Chat::open(wide, working(over.clone(), TURN, RUNS));
    let earlier = end(&mut chat, 17);
    let running = chat.place(&names::WORKING);
    assert_eq!(
        (running.left(), running.right()),
        (earlier.left(), earlier.right())
    );
    assert!(running.left() > px(300.), "it is in the middle");
    chat.show(over);
    assert_eq!(end(&mut chat, 19).left(), earlier.left());
}

#[test]
fn the_time_of_a_turn_fits_beside_its_buttons() {
    for width in [172., 182., 332., 912.] {
        let mut rows = turns(1..2);
        rows[1].metrics = serde_json::from_value(json!([{ "label": "Tokens", "value": "1,234" }]))
            .expect("metrics");
        let mut chat = Chat::open(size(px(width), px(700.)), feed(rows));
        let places = |chat: &mut Chat| {
            let own = end(chat, 3);
            let time = chat.place(&names::turn_time("row-3"));
            let buttons = [names::copy_turn("row-3"), names::turn_stats("row-3")];
            (own, time, buttons.map(|name| chat.place(&name)))
        };
        let before = places(&mut chat);
        let (own, time, [copy, stats]) = before;
        assert!(copy.right() <= stats.left() && stats.right() <= time.left());
        assert!(
            time.right() <= own.right() && time.bottom() <= own.bottom(),
            "{width}"
        );
        chat.driver.hover(&names::turn_time("row-3"));
        chat.settle();
        assert_eq!(places(&mut chat), before, "{width}");
    }
}

/// From `agent-consecutive-turns.spec.ts`.
#[test]
fn a_message_stays_as_it_is_when_the_agent_has_it() {
    let own = names::prompt("row-18");
    let mut sent = working(last_turn(&[]), TURN, RUNS);
    sent = change(&sent, |open| open.sending = vec!["row-18".into()]);
    let mut chat = Chat::open(DESKTOP, sent.clone());
    let (prompt, running) = (chat.place(&own), chat.place(&names::WORKING));
    let mut heard = change(&sent, |open| open.sending.clear());
    heard.rewinds = Rc::from([AgentRewindMode::Conversation]);
    chat.show(heard);
    assert!(chat.has(&names::rewind("row-18")));
    assert_eq!(chat.place(&own), prompt);
    assert_eq!(chat.place(&names::WORKING), running);
}
