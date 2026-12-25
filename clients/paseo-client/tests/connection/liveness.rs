//! Whether a connection still lives. The cases come from Paseo's own tests of its client.

use crate::support::{Pong, Rig, ms, settings};
use paseo_client::connection::{Effect, State};
use paseo_client::questions::Failure;
use std::time::Duration;

const TIMED_OUT: (u16, &str) = (1001, "Liveness check timed out");

fn rig(pong: Pong) -> Rig {
    Rig::connected_with(settings(), pong)
}

fn measured(rig: &Rig) -> Vec<Result<Duration, String>> {
    let measured = rig.effects.iter().filter_map(|effect| match effect {
        Effect::Measured(_, result) => Some(result.clone().map_err(|error| error.to_string())),
        _ => None,
    });
    measured.collect()
}

fn measure(rig: &mut Rig, patience: u64) {
    rig.does(|connection, now| {
        connection.measure(now, ms(patience)).unwrap();
    });
}

#[test]
fn a_dead_connection_is_replaced_at_once_when_the_user_looks() {
    let mut rig = rig(Pong::Never);
    rig.came_to_front();
    assert_eq!(rig.pings(0), [0]);
    rig.advance(5000);
    assert_eq!(rig.pings(0), [0, 5000]);
    rig.advance(4999);
    assert!(rig.closes(0).is_empty());
    rig.advance(1);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
    assert_eq!(rig.attempts(), 2);
    rig.welcome(1);
    rig.advance(10_000);
    assert_eq!(rig.pings(1), [20_000]);
    assert!(rig.is_connected());
}

#[test]
fn a_healthy_connection_stays_when_the_user_looks_twice() {
    let mut rig = rig(Pong::After(ms(100)));
    rig.came_to_front();
    rig.came_to_front();
    rig.advance(3000);
    assert!(rig.is_connected());
    assert_eq!(rig.pings(0), [0]);
}

#[test]
fn parts_of_a_message_prove_life_until_they_stop() {
    let mut rig = rig(Pong::Never);
    rig.came_to_front();
    measure(&mut rig, 5000);
    for part in 0..9 {
        rig.advance(4000);
        rig.say_chunk(0, part == 0);
    }
    let failed = "Latency measurement timed out (5000ms)";
    assert_eq!(measured(&rig), [Err(failed.into())]);
    assert_eq!(rig.pings(0), [0, 15_000]);
    rig.advance(19_000);
    assert_eq!(rig.pings(0), [0, 15_000, 40_000]);
    rig.advance(24_999);
    assert!(rig.closes(0).is_empty());
    rig.advance(1);
    assert_eq!(rig.pings(0), [0, 15_000, 40_000, 65_000]);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
}

#[test]
fn the_second_window_can_save_the_connection() {
    let mut rig = rig(Pong::Never);
    rig.came_to_front();
    rig.advance(3001);
    for part in 0..5 {
        rig.advance(4000);
        rig.say_chunk(0, part == 0);
    }
    assert_eq!(rig.pings(0), [0, 5000, 20_000]);
    assert!(rig.closes(0).is_empty());
}

#[test]
fn a_ping_from_before_the_sleep_does_not_count() {
    let mut rig = rig(Pong::Never);
    rig.advance(24_990);
    rig.came_to_front();
    assert_eq!(rig.pings(0), [10_000, 24_990]);
    rig.advance(5000);
    assert!(rig.closes(0).is_empty());
    assert_eq!(rig.pings(0), [10_000, 24_990, 29_990]);
    rig.advance(5000);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
    assert_eq!(rig.attempts(), 2);
}

#[test]
fn a_miss_from_before_the_sleep_does_not_count() {
    let mut rig = rig(Pong::Never);
    rig.advance(25_000);
    rig.came_to_front();
    assert_eq!(rig.pings(0), [10_000, 25_000]);
    rig.advance(5000);
    assert!(rig.closes(0).is_empty());
    assert_eq!(rig.pings(0), [10_000, 25_000, 30_000]);
    rig.advance(5000);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
}

#[test]
fn a_slow_connection_survives() {
    let mut rig = rig(Pong::Never);
    rig.advance(25_000);
    rig.pong(0, Pong::After(ms(5500)));
    rig.came_to_front();
    rig.advance(60_000);
    assert!(rig.is_connected());
    assert_eq!(rig.attempts(), 1);
}

#[test]
fn a_late_answer_brings_back_the_usual_pace() {
    let mut rig = rig(Pong::After(ms(5500)));
    rig.came_to_front();
    rig.advance(60_000);
    assert!(rig.is_connected());
    assert_eq!(rig.pings(0), [0, 5000, 15_500, 31_000, 46_500]);
}

#[test]
fn a_measurement_keeps_its_own_time_and_the_check_follows() {
    let mut rig = rig(Pong::Never);
    measure(&mut rig, 1000);
    rig.came_to_front();
    assert_eq!(rig.pings(0), [0]);
    rig.advance(1000);
    let failed = "Latency measurement timed out (1000ms)";
    assert_eq!(measured(&rig), [Err(failed.into())]);
    rig.advance(5000);
    assert_eq!(rig.pings(0), [0, 1000, 6000]);
    assert!(rig.closes(0).is_empty());
    rig.advance(5000);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
}

#[test]
fn what_came_before_the_user_looked_proves_nothing() {
    let mut rig = rig(Pong::Never);
    measure(&mut rig, 5000);
    rig.say_chunk(0, true);
    rig.came_to_front();
    rig.advance(10_000);
    assert_eq!(rig.pings(0), [0, 5000, 10_000]);
    assert!(rig.closes(0).is_empty());
    rig.advance(5000);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
}

#[test]
fn a_measurement_ends_with_any_answer() {
    let mut early = rig(Pong::After(ms(2000)));
    early.advance(10_000);
    measure(&mut early, 5000);
    early.advance(1000);
    early.came_to_front();
    assert_eq!(early.pings(0), [10_000, 11_000]);
    early.advance(1000);
    assert_eq!(measured(&early), [Ok(ms(2000))]);
    early.advance(19_000);
    assert_eq!(early.pings(0), [10_000, 11_000, 22_000]);
    assert!(early.is_connected());

    let mut late = rig(Pong::After(ms(7000)));
    late.advance(10_000);
    measure(&mut late, 10_000);
    late.advance(1000);
    late.came_to_front();
    late.advance(5000);
    assert_eq!(late.pings(0), [10_000, 11_000, 16_000]);
    late.advance(1000);
    assert_eq!(measured(&late), [Ok(ms(7000))]);
    late.advance(10_000);
    assert_eq!(late.pings(0), [10_000, 11_000, 16_000, 27_000]);
    assert!(late.is_connected());
}

#[test]
fn a_window_that_the_system_slept_through_does_not_count() {
    for looks_first in [true, false] {
        let mut rig = rig(Pong::Never);
        rig.came_to_front();
        rig.advance(5000);
        assert_eq!(rig.pings(0), [0, 5000]);
        rig.sleep(60_000);
        rig.pong(0, Pong::After(ms(0)));
        if looks_first {
            rig.came_to_front();
        }
        rig.advance(5000);
        if !looks_first {
            rig.came_to_front();
        }
        rig.advance(1000);
        assert!(rig.is_connected(), "{looks_first}");
        assert_eq!(rig.attempts(), 1);
    }
}

#[test]
fn a_dead_connection_gets_two_new_windows_after_another_sleep() {
    let mut rig = rig(Pong::Never);
    rig.came_to_front();
    rig.advance(5000);
    rig.say_chunk(0, true);
    rig.sleep(60_000);
    rig.came_to_front();
    rig.advance(5000);
    assert_eq!(rig.pings(0), [0, 5000, 10_000]);
    rig.advance(5000);
    assert!(rig.closes(0).is_empty());
    assert_eq!(rig.pings(0), [0, 5000, 10_000, 15_000]);
    rig.advance(5000);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
}

#[test]
fn looking_again_and_again_does_not_start_over() {
    let mut rig = rig(Pong::Never);
    rig.came_to_front();
    for _ in 0..9 {
        rig.advance(1000);
        rig.came_to_front();
        assert!(rig.closes(0).is_empty());
    }
    assert_eq!(rig.pings(0), [0, 5000]);
    rig.advance(1000);
    assert_eq!(rig.closes(0), [TIMED_OUT]);
}

#[test]
fn a_late_answer_of_the_old_connection_does_not_count_for_the_new() {
    let mut rig = rig(Pong::Never);
    rig.pong(1, Pong::Never);
    rig.came_to_front();
    rig.advance(10_000);
    rig.welcome(1);
    rig.came_to_front();
    assert_eq!(rig.pings(1), [10_000]);
    rig.advance(2000);
    rig.say_pong(0);
    rig.advance(8000);
    assert_eq!(rig.pings(1), [10_000, 15_000]);
    assert_eq!(rig.closes(1), [TIMED_OUT]);
}

#[test]
fn closing_ends_the_checks() {
    let mut rig = rig(Pong::Never);
    rig.came_to_front();
    rig.advance(5000);
    rig.does(|connection, _| connection.close());
    rig.advance(60_000);
    assert_eq!(rig.pings(0), [0, 5000]);
    assert_eq!(rig.closes(0), [(1000, "Client closed")]);
    assert_eq!(rig.attempts(), 1);
    assert_eq!(rig.connection.state(), &State::Closed);
    assert_eq!(rig.connection.wake_at(), None);
}

#[test]
fn without_reconnecting_it_stays_down() {
    let mut rig = rig(Pong::Never);
    rig.connection.set_reconnects(false);
    rig.came_to_front();
    rig.advance(20_000);
    let down = State::Disconnected {
        reason: Some("Liveness check timed out (5000ms)".into()),
        retry_at: None,
    };
    assert_eq!(rig.connection.state(), &down);
    assert_eq!(rig.attempts(), 1);
}

#[test]
fn after_the_attempt_at_once_the_usual_waits_follow() {
    let mut rig = rig(Pong::Never);
    rig.came_to_front();
    rig.advance(10_000);
    assert_eq!(rig.attempts(), 2);
    rig.close(1, None, "connection refused");
    rig.advance(1499);
    assert_eq!(rig.attempts(), 2);
    rig.advance(1);
    assert_eq!(rig.attempts(), 3);
}

#[test]
fn regular_checks_find_a_dead_connection() {
    let mut rig = rig(Pong::Never);
    rig.connection.set_reconnects(false);
    rig.advance(49_999);
    assert!(rig.is_connected());
    rig.advance(1);
    assert_eq!(
        rig.connection.last_error(),
        Some("Liveness check timed out (15000ms)")
    );
    assert_eq!(rig.closes(0), [TIMED_OUT]);
}

#[test]
fn regular_checks_keep_their_pace() {
    let mut fast = rig(Pong::After(ms(0)));
    fast.advance(9999);
    assert!(fast.pings(0).is_empty());
    fast.advance(20_001);
    assert_eq!(fast.pings(0), [10_000, 20_000, 30_000]);
    fast.close(0, None, "daemon shutting down");
    fast.advance(1000);
    assert_eq!(fast.pings(0).len(), 3);

    let mut slow = rig(Pong::After(ms(5500)));
    slow.advance(600_000);
    assert!(slow.is_connected());
    assert_eq!(slow.connection.round_trip(), Some(ms(5500)));

    let mut once = rig(Pong::Never);
    once.advance(15_000);
    once.pong(0, Pong::After(ms(0)));
    once.advance(25_000);
    assert!(once.is_connected());
}

#[test]
fn a_ping_is_only_missed_after_its_time() {
    let mut alive = rig(Pong::After(ms(14_900)));
    alive.advance(24_900);
    assert_eq!(alive.connection.round_trip(), Some(ms(14_900)));

    let mut missed = rig(Pong::After(ms(15_100)));
    missed.advance(25_000);
    assert_eq!(missed.pings(0), [10_000]);
    assert!(missed.is_connected());
    assert_eq!(missed.connection.round_trip(), None);
}

#[test]
fn it_only_checks_regularly_if_it_should() {
    let mut settings = settings();
    settings.checks_regularly = false;
    let mut rig = Rig::connected_with(settings, Pong::After(ms(0)));
    rig.advance(60_000);
    assert!(rig.pings(0).is_empty());
}

#[test]
fn a_check_that_joins_a_measurement_saves_its_time() {
    let mut rig = rig(Pong::After(ms(2000)));
    rig.advance(9000);
    measure(&mut rig, 5000);
    rig.advance(2000);
    assert_eq!(measured(&rig), [Ok(ms(2000))]);
    assert_eq!(rig.connection.round_trip(), Some(ms(2000)));
}

#[test]
fn measurements_never_end_a_connection() {
    let mut rig = rig(Pong::Never);
    for _ in 0..2 {
        measure(&mut rig, 1000);
        rig.advance(1000);
    }
    assert_eq!(rig.pings(0), [0, 1000]);
    assert!(rig.is_connected());

    // One that a regular check joined does not count as a miss either.
    rig.advance(7000);
    measure(&mut rig, 5000);
    rig.advance(30_500);
    assert!(rig.is_connected());
}

#[test]
fn a_measurement_needs_a_connection() {
    let mut rig = Rig::new(settings());
    let failure = rig.connection.measure(rig.now, ms(1000)).unwrap_err();
    assert!(matches!(failure, Failure::Lost { sent: false, .. }));

    let mut rig = Rig::connected_with(settings(), Pong::Never);
    measure(&mut rig, 5000);
    rig.close(0, None, "gone");
    assert_eq!(measured(&rig), [Err("gone".into())]);
}
