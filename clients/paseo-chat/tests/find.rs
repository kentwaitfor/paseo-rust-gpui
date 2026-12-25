//! The original tests the same in `chat-find/model.test.ts`.

use std::sync::Arc;
use std::time::Duration;

use paseo_chat::find::{Failure, Find, Hit, Page, Phase, Revealed, Role, Run, Task, Which};
use paseo_client::chat::{Content, Coverage, Position, Prompt, Reply, Row, Time};
use paseo_client::chats::OpenChat;
use paseo_client::time::Moment;

fn at(milliseconds: u64) -> Moment {
    let steady = Duration::from_millis(milliseconds);
    Moment {
        steady,
        wall: steady,
    }
}

fn row(seq: i64, content: Content) -> Arc<Row> {
    Arc::new(Row {
        id: format!("row-{seq}"),
        position: Some(Position {
            epoch: "epoch".into(),
            start: seq,
            seq,
        }),
        turn: None,
        time: Time::default(),
        metrics: Vec::new(),
        content,
    })
}

fn reply(seq: i64) -> Arc<Row> {
    row(
        seq,
        Content::Reply(Reply {
            text: String::new(),
            message_id: None,
        }),
    )
}

fn prompt(seq: i64) -> Arc<Row> {
    row(seq, Content::Prompt(Prompt::default()))
}

fn history(epoch: &str, rows: Vec<Arc<Row>>, rewound: Option<i64>) -> Arc<OpenChat> {
    let mut open = OpenChat::default();
    open.chat.rows.settled = rows;
    open.chat.coverage = Some(Coverage {
        epoch: epoch.into(),
        start: 1,
        end: 9,
        segment: None,
        islands: Vec::new(),
    });
    open.rewound = rewound;
    Arc::new(open)
}

fn page(hits: &[(i64, usize)], next: Option<i64>) -> Option<Page> {
    let hits = hits.iter().map(|&(seq, count)| Hit {
        seq,
        role: Role::Assistant,
        count,
    });
    Some(Page {
        epoch: "epoch".into(),
        hits: hits.collect(),
        next,
    })
}

fn revealed(at: usize, count: usize) -> Option<Revealed> {
    Some(Revealed { at, count })
}

/// What is to be done now, apart from forgetting the last match.
fn task(find: &mut Find) -> Option<Task> {
    let mut tasks = std::iter::from_fn(|| find.next_task());
    let task = tasks.find(|task| *task != Task::Forget);
    assert_eq!(
        tasks.find(|task| *task != Task::Forget),
        None,
        "one at a time"
    );
    task
}

fn asked(find: &mut Find) -> (Run, Option<i64>) {
    match task(find) {
        Some(Task::Search { run, query, cursor }) => {
            assert_eq!(query, "target");
            (run, cursor)
        }
        task => panic!("no search but {task:?}"),
    }
}

fn wanted(find: &mut Find) -> (Run, i64) {
    match task(find) {
        Some(Task::Load { run, place }) => (run, place.seq),
        task => panic!("nothing to load but {task:?}"),
    }
}

fn shown(find: &mut Find) -> (Run, String, Which) {
    match task(find) {
        Some(Task::Reveal { run, id, which }) => (run, id, which),
        task => panic!("nothing to show but {task:?}"),
    }
}

/// Somebody looks for something, and stopped writing.
fn searching(rows: Vec<Arc<Row>>) -> Find {
    let mut find = Find::default();
    find.open(history("epoch", rows, None), at(0));
    find.set_query("target", at(0));
    assert_eq!(find.phase(), Phase::Searching);
    find.tick(at(119));
    assert_eq!(task(&mut find), None);
    find.tick(at(120));
    find
}

/// The daemon found these, and the first one is shown.
fn found(rows: Vec<Arc<Row>>, hits: &[(i64, usize)], count: usize) -> Find {
    let mut find = searching(rows);
    let (run, _) = asked(&mut find);
    find.answered(run, page(hits, None));
    let (run, _, _) = shown(&mut find);
    find.revealed(run, revealed(0, count));
    find
}

#[test]
fn an_older_message_is_loaded_and_counts_once() {
    let mut find = searching(vec![]);
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[(1, 1), (3, 1)], None));
    let (run, seq) = wanted(&mut find);
    assert_eq!(seq, 1);
    find.loaded(run, true, at(200));
    assert_eq!(task(&mut find), None, "it is not in the chat yet");
    // Both hits are in one message, which got its last number with the second one.
    find.show(history("epoch", vec![reply(3)], None));
    let (run, id, which) = shown(&mut find);
    assert_eq!((id.as_str(), which), ("row-3", Which::At(0)));
    find.revealed(run, revealed(0, 2));
    assert_eq!(find.phase(), Phase::Ready { at: 0, count: 2 });

    find.next();
    let (run, _, which) = shown(&mut find);
    assert_eq!(which, Which::At(1));
    find.revealed(run, revealed(1, 2));
    assert_eq!(find.phase(), Phase::Ready { at: 1, count: 2 });
    find.next();
    let (run, _, which) = shown(&mut find);
    assert_eq!(which, Which::At(0), "it starts again");
    find.revealed(run, revealed(0, 2));
    find.previous();
    let (run, _, which) = shown(&mut find);
    assert_eq!(which, Which::Last);
    find.revealed(run, revealed(1, 2));
    assert_eq!(find.phase(), Phase::Ready { at: 1, count: 2 });
}

#[test]
fn a_message_that_does_not_show_the_text_is_left_out() {
    let mut find = found(vec![reply(1), reply(2)], &[(1, 1), (2, 1)], 0);
    let (run, id, _) = shown(&mut find);
    assert_eq!(id, "row-2");
    find.revealed(run, revealed(0, 1));
    assert_eq!(find.selected(), Some("row-2"));
    assert_eq!(find.phase(), Phase::Ready { at: 0, count: 1 });
}

#[test]
fn it_ends_if_no_message_shows_the_text() {
    let mut find = found(vec![reply(1)], &[(1, 1)], 0);
    assert_eq!(task(&mut find), None);
    assert_eq!(find.phase(), Phase::Ready { at: 0, count: 0 });
    assert_eq!(find.selected(), None);
    find.next();
    assert_eq!(task(&mut find), None);
}

#[test]
fn an_answer_after_closing_changes_nothing() {
    let mut find = searching(vec![reply(1)]);
    let (run, _) = asked(&mut find);
    find.close();
    find.answered(run, page(&[(1, 1)], None));
    assert_eq!(task(&mut find), None);
    assert!(!find.is_open());
    assert_eq!(find.phase(), Phase::Idle);
}

#[test]
fn it_looks_again_for_the_same_when_it_opens_again() {
    let mut find = found(vec![reply(1)], &[(1, 1)], 1);
    find.close();
    find.open(history("epoch", vec![reply(1)], None), at(500));
    find.tick(at(620));
    asked(&mut find);
}

#[test]
fn a_failed_search_can_be_tried_again() {
    let mut find = searching(vec![]);
    let (run, _) = asked(&mut find);
    find.answered(run, None);
    assert_eq!(find.phase(), Phase::Failed(Failure::Connection));
    find.retry(at(1000));
    find.tick(at(1120));
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[], None));
    assert_eq!(find.phase(), Phase::Ready { at: 0, count: 0 });
}

#[test]
fn messages_that_do_not_load_are_a_failed_connection() {
    let mut find = searching(vec![]);
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[(1, 1)], None));
    let (run, _) = wanted(&mut find);
    find.loaded(run, false, at(200));
    assert_eq!(find.phase(), Phase::Failed(Failure::Connection));
}

#[test]
fn a_message_that_never_gets_there_can_not_be_shown() {
    let mut find = searching(vec![]);
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[(1, 1)], None));
    let (run, _) = wanted(&mut find);
    find.loaded(run, true, at(200));
    assert_eq!(find.wake_at(), Some(Duration::from_millis(5200)));
    find.tick(at(5200));
    assert_eq!(find.phase(), Phase::Failed(Failure::Reveal));
}

#[test]
fn an_answer_is_not_looked_for_after_the_next_prompt() {
    let mut find = searching(vec![prompt(2), reply(3)]);
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[(1, 1)], None));
    let (run, _) = wanted(&mut find);
    find.loaded(run, true, at(200));
    assert_eq!(task(&mut find), None);
}

#[test]
fn another_history_ends_the_search() {
    let mut find = found(vec![reply(1)], &[(1, 1)], 1);
    find.show(history("epoch-2", vec![reply(1)], None));
    assert_eq!(find.phase(), Phase::Failed(Failure::HistoryChanged));
}

#[test]
fn a_page_of_another_history_ends_the_search() {
    let mut find = Find::default();
    find.open(history("epoch-2", vec![], None), at(0));
    find.set_query("target", at(0));
    find.tick(at(120));
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[(1, 1)], None));
    assert_eq!(find.phase(), Phase::Failed(Failure::HistoryChanged));
}

#[test]
fn a_rewind_ends_the_search() {
    let mut find = found(vec![reply(1), reply(2)], &[(2, 1)], 1);
    assert_eq!(find.selected(), Some("row-2"));
    find.show(history("epoch", vec![reply(1)], Some(3)));
    assert_eq!(find.phase(), Phase::Failed(Failure::HistoryChanged));
    assert_eq!(find.selected(), None);
    // What is searched from now on is what the rewind left.
    find.retry(at(1000));
    find.tick(at(1120));
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[(1, 1)], None));
    shown(&mut find);
}

#[test]
fn a_rewind_between_two_pages_ends_the_search() {
    let mut find = searching(vec![reply(1), reply(2)]);
    let (run, cursor) = asked(&mut find);
    assert_eq!(cursor, None);
    find.answered(run, page(&[(2, 1)], Some(2)));
    let (run, cursor) = asked(&mut find);
    assert_eq!(cursor, Some(2));
    find.show(history("epoch", vec![reply(1)], Some(3)));
    find.answered(run, page(&[(1, 1)], None));
    assert_eq!(find.phase(), Phase::Failed(Failure::HistoryChanged));
    assert_eq!(task(&mut find), None);
}

#[test]
fn a_rewind_on_the_way_to_another_match_ends_the_search() {
    for step in [Find::next, Find::previous] {
        let mut find = found(vec![reply(1), reply(2)], &[(1, 1), (2, 1)], 1);
        step(&mut find);
        let (run, id, _) = shown(&mut find);
        assert_eq!(id, "row-2");
        find.show(history("epoch", vec![reply(1)], Some(3)));
        find.revealed(run, revealed(0, 1));
        assert_eq!(find.phase(), Phase::Failed(Failure::HistoryChanged));
        assert_eq!(find.selected(), None);
    }
}

#[test]
fn it_finds_something_before_the_chat_is_there() {
    let mut find = Find::default();
    find.open(Arc::default(), at(0));
    find.set_query("target", at(0));
    find.tick(at(120));
    let (run, _) = asked(&mut find);
    find.answered(run, page(&[(1, 1)], None));
    let (run, _) = wanted(&mut find);
    find.show(history("epoch", vec![reply(1)], None));
    find.loaded(run, true, at(200));
    let (run, _, _) = shown(&mut find);
    find.revealed(run, revealed(0, 1));
    assert_eq!(find.phase(), Phase::Ready { at: 0, count: 1 });
}

#[test]
fn the_position_is_of_the_whole_chat() {
    let mut find = found(vec![reply(1), reply(2)], &[(1, 2), (2, 3)], 2);
    assert_eq!(find.phase(), Phase::Ready { at: 0, count: 5 });
    find.next();
    let (run, _, _) = shown(&mut find);
    find.revealed(run, revealed(1, 2));
    assert_eq!(find.phase(), Phase::Ready { at: 1, count: 5 });
    find.next();
    let (run, _, _) = shown(&mut find);
    find.revealed(run, revealed(0, 1));
    assert_eq!(find.selected(), Some("row-2"));
    // The daemon counted what is not on the page.
    assert_eq!(find.phase(), Phase::Ready { at: 2, count: 3 });
    find.previous();
    let (run, id, which) = shown(&mut find);
    assert_eq!((id.as_str(), which), ("row-1", Which::Last));
    find.revealed(run, revealed(1, 2));
    assert_eq!(find.phase(), Phase::Ready { at: 1, count: 3 });
}

#[test]
fn nothing_to_look_for_is_no_search() {
    let mut find = found(vec![reply(1)], &[(1, 1)], 1);
    find.set_query("  ", at(1000));
    assert_eq!(find.phase(), Phase::Idle);
    assert_eq!(find.wake_at(), None);
    assert_eq!(find.selected(), None);
}
