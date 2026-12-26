//! What the original's own tests ask of its outline.

use std::time::Duration;

use paseo_chat::outline::{
    HEIGHT, Intent, LINE, MOST_TICKS, Point, Prompt, Ticks, current, growth,
};

const REST: Duration = Duration::from_millis(150);

fn prompts(numbers: &[i64]) -> Vec<Prompt> {
    let prompt = |&seq| Prompt {
        seq,
        preview: format!("prompt {seq}").into(),
    };
    numbers.iter().map(prompt).collect()
}

#[test]
fn ticks_grow_less_the_farther_away_they_are() {
    let sizes = [0, 1, 2, 3, 13].map(growth);
    assert_eq!((sizes[0], sizes[3], sizes[4]), (1., 0., 0.));
    assert!(sizes[..4].is_sorted_by(|near, far| near > far), "{sizes:?}");
}

#[test]
fn the_reader_is_below_the_last_prompt_before_the_top() {
    let prompts = prompts(&[2, 9, 20]);
    let at = [9, 14, 20, 99, 1].map(|seq| current(&prompts, Some(seq)));
    assert_eq!(at, [Some(1), Some(1), Some(2), Some(2), None]);
    assert_eq!(current(&prompts, None), None);
    assert_eq!(current(&[], Some(42)), None);
}

#[test]
fn only_a_long_chat_has_a_list() {
    let has_list = [2, 24, 25, 150].map(|count| Ticks::of(count).has_list());
    assert_eq!(has_list, [false, false, true, true]);
    assert_eq!(Ticks::of(7).prompts(3), 3..4);
}

#[test]
fn each_prompt_has_one_tick() {
    for count in [25, 40, 150, 500] {
        let ticks = Ticks::of(count);
        let ranges: Vec<_> = (0..MOST_TICKS).map(|tick| ticks.prompts(tick)).collect();
        assert_eq!((ranges[0].start, ranges[MOST_TICKS - 1].end), (0, count));
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].end, pair[1].start);
        }
        for prompt in 0..count {
            let tick = ticks.of_prompt(prompt).expect("a tick");
            assert!(ranges[tick].contains(&prompt), "{prompt} of {count}");
        }
        assert_eq!(ticks.of_prompt(count), None);
    }
    assert_eq!(Ticks::of(150).prompts(5), 31..37);
    assert_eq!(Ticks::of(0).of_prompt(0), None);
}

#[test]
fn a_tick_goes_to_the_middle_of_its_prompts() {
    let ticks = Ticks::of(150);
    let goals = [0, 5, 23].map(|tick| ticks.goal(tick));
    assert_eq!(goals, [Some(0), Some(33), Some(149)]);
    assert_eq!(Ticks::of(0).goal(0), None);
}

#[test]
fn the_list_has_the_tick_in_its_middle() {
    let ticks = Ticks::of(150);
    assert_eq!(ticks.list_at(5, HEIGHT), 29. * LINE);
    assert_eq!(ticks.list_at_prompt(0, HEIGHT), 0.);
    assert_eq!(ticks.list_at_prompt(149, HEIGHT), 139. * LINE);
    // With less room, the last prompt still shows as a whole.
    assert_eq!(ticks.list_at_prompt(149, 224.), 150. * LINE + 8. - 224.);
}

#[test]
fn only_the_lines_around_the_view_are_drawn() {
    let lines = Ticks::of(500).drawn_lines(29. * LINE, HEIGHT);
    assert!(lines.start <= 28 && lines.end >= 41 && lines.len() < 30);
    assert_eq!(Ticks::of(500).drawn_lines(0., HEIGHT).start, 0);
    assert_eq!(Ticks::of(30).drawn_lines(20. * LINE, HEIGHT).end, 30);
}

const fn at(x: f32, y: f32) -> Point {
    Point { x, y }
}

const fn after(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

#[test]
fn a_mouse_that_moves_along_the_ticks_wants_the_one_where_it_is_then() {
    let mut intent = Intent::default();
    intent.enter(at(20., 10.));
    for (tick, y) in [(1, 30.), (2, 50.), (3, 60.)] {
        assert!(!intent.point_at(tick, after(tick as u64 * 40)));
        intent.move_to(at(20., y), after(tick as u64 * 40));
    }
    assert_eq!(intent.wake_at(), Some(after(40) + REST));
    assert_eq!(intent.wake(after(100)), None, "too early");
    assert_eq!(intent.wake(after(190)), Some(3));
    assert!(intent.point_at(5, after(200)), "at once from now on");
    assert_eq!(intent.wake_at(), None);
}

#[test]
fn a_mouse_that_crosses_the_ticks_wants_nothing() {
    let mut intent = Intent::default();
    intent.enter(at(36., 20.));
    intent.point_at(1, after(0));
    for (step, x) in [(1, 30.), (2, 24.), (3, 18.)] {
        let now = after(step * 100);
        assert_eq!(intent.wake(now), None);
        intent.move_to(at(x, 20.), now);
        assert_eq!(intent.wake_at(), Some(now + REST));
    }
    intent.leave();
    assert_eq!(intent.wake_at(), None);
}

#[test]
fn a_mouse_that_was_away_has_to_rest_again() {
    let mut intent = Intent::default();
    intent.point_at(1, after(0));
    assert_eq!(intent.wake(REST), Some(1));
    intent.leave();
    assert!(!intent.point_at(2, after(200)));
    assert_eq!(intent.wake_at(), Some(after(200) + REST));
}
