//! What Paseo's own tests of its model say, with the steps that there are.

use paseo_setup::{Host, Open, Setup, State, Step};

const FRESH: Host = Host {
    is_connected: true,
    has_projects: Some(false),
};

fn open(setup: &Setup) -> Open {
    let State::Open(open) = setup.state() else {
        panic!("it is not open");
    };
    open
}

/// Continues from whatever step there is.
fn advance(setup: &mut Setup) {
    setup.next(open(setup).visit());
}

fn opened() -> Setup {
    let mut setup = Setup::new(false);
    setup.look_at(FRESH);
    setup
}

#[test]
fn it_opens_for_a_connected_daemon_without_projects() {
    let setup = opened();
    assert_eq!(open(&setup).step(), Step::Appearance);
    assert!(open(&setup).is_first());
}

#[test]
fn it_waits_until_the_daemon_told_of_its_projects() {
    let mut setup = Setup::new(false);
    for host in [
        Host {
            is_connected: false,
            ..FRESH
        },
        Host {
            has_projects: None,
            ..FRESH
        },
    ] {
        setup.look_at(host);
        assert_eq!(setup.state(), State::Deciding);
    }
    setup.look_at(FRESH);
    assert!(matches!(setup.state(), State::Open(_)));
}

#[test]
fn it_stays_away_from_a_daemon_with_projects_also_after_they_are_removed() {
    let mut setup = Setup::new(false);
    setup.look_at(Host {
        has_projects: Some(true),
        ..FRESH
    });
    setup.look_at(FRESH);
    assert_eq!(setup.state(), State::Hidden);
}

#[test]
fn it_stays_away_once_somebody_was_done_with_it() {
    let mut setup = Setup::new(true);
    setup.look_at(FRESH);
    assert_eq!(setup.state(), State::Hidden);
    setup.reopen();
    assert_eq!(open(&setup).step(), Step::Appearance);
}

#[test]
fn it_stays_open_when_the_daemon_gets_its_first_project() {
    let mut setup = opened();
    advance(&mut setup);
    setup.look_at(Host {
        has_projects: Some(true),
        ..FRESH
    });
    assert_eq!(open(&setup).step(), Step::Providers);
}

#[test]
fn it_never_leaves_its_steps() {
    let mut setup = opened();
    let visit = open(&setup).visit();
    setup.back();
    setup.go_to(Step::Appearance);
    assert_eq!(open(&setup).visit(), visit);
    for _ in 1..Step::ALL.len() {
        advance(&mut setup);
    }
    assert!(open(&setup).is_last());
    setup.go_to(Step::Projects);
    assert_eq!(open(&setup).step(), Step::Projects);
    setup.back();
    assert_eq!(open(&setup).step(), Step::Providers);
}

#[test]
fn what_took_too_long_does_not_move_another_visit() {
    let mut setup = opened();
    setup.go_to(Step::Projects);
    let seen = open(&setup).visit();
    // The user leaves the step and comes back.
    setup.go_to(Step::Appearance);
    setup.go_to(Step::Projects);
    setup.next(seen);
    assert_eq!(open(&setup).step(), Step::Projects);
    // Or closes the setup and opens it again.
    setup.complete();
    setup.next(seen);
    assert_eq!(setup.state(), State::Hidden);
    setup.reopen();
    setup.go_to(Step::Projects);
    setup.next(seen);
    assert_eq!(open(&setup).step(), Step::Projects);
}

#[test]
fn going_on_from_the_last_step_completes_it() {
    let mut setup = opened();
    setup.go_to(Step::Orchestration);
    let seen = open(&setup).visit();
    setup.back();
    setup.next(seen);
    assert_eq!(open(&setup).step(), Step::Projects);
    advance(&mut setup);
    advance(&mut setup);
    assert_eq!(setup.state(), State::Hidden);
    setup.look_at(FRESH);
    assert_eq!(setup.state(), State::Hidden);
}
