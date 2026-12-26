//! Connecting, and connecting again. The cases come from Paseo's own tests of its client.

use crate::support::{Pong, Rig, ms, server_info, settings};
use paseo_client::connection::{Effect, Retry, State};
use paseo_client::frames::Frame;
use paseo_client::hello::Password;
use paseo_client::questions::Failure;
use serde_json::json;

#[test]
fn it_says_hello_and_waits_for_the_daemon_to_answer() {
    let mut settings = settings();
    settings.introduction.password = Password::new("two words".into());
    let mut rig = Rig::new(settings);
    rig.connect();
    rig.open(0);
    let (_, hello) = &rig.sent[0];
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["clientId"], "test");
    assert_eq!(hello["clientType"], "cli");
    assert_eq!(hello["protocolVersion"], 1);
    let auth = json!({ "kind": "password", "password": "two words" });
    assert_eq!(hello["auth"], auth);
    assert_eq!(
        hello["capabilities"]["frame_codecs"],
        json!(["deflate-raw"])
    );
    assert_eq!(hello["capabilities"]["owned_subscriptions"], true);
    assert_eq!(rig.connection.state(), &State::Connecting { failures: 0 });

    rig.say(0, &server_info(&json!({})));
    assert!(rig.is_connected());
    assert_eq!(rig.settled(), [&Ok(())]);
    assert_eq!(rig.connection.server().unwrap().server_id, "srv_test");
}

#[test]
fn it_does_not_compress_on_this_machine() {
    let mut settings = settings();
    settings.address = "ws://127.0.0.1:1/ws".parse().unwrap();
    let mut rig = Rig::new(settings);
    rig.connect();
    rig.open(0);
    assert!(rig.sent[0].1["capabilities"].get("frame_codecs").is_none());
}

#[test]
fn it_compresses_once_the_daemon_can() {
    let mut rig = Rig::new(settings());
    rig.connect();
    rig.open(0);
    assert!(rig.sent_bytes.is_empty());
    rig.say(0, &server_info(&json!({ "frameCodecs": ["deflate-raw"] })));
    rig.does(|connection, _| connection.send_bytes(vec![7; 5000]).unwrap());
    assert_eq!(rig.sent_bytes[0].1[..4], [0x31, 1, 1, 7]);
}

#[test]
fn a_daemon_that_never_answers_is_given_up() {
    let mut rig = Rig::new(settings());
    rig.connection.set_reconnects(false);
    rig.connect();
    rig.advance(14_999);
    assert!(rig.settled().is_empty());
    rig.advance(1);
    let [Err(failure)] = rig.settled()[..] else {
        panic!("{:?}", rig.effects);
    };
    assert_eq!(failure.to_string(), "Connection timed out");
    assert_eq!(rig.closes(0), [(1001, "Connection timed out")]);
}

#[test]
fn each_failure_doubles_the_wait() {
    let mut rig = Rig::connected();
    rig.close(0, Some(1006), "");
    let mut daemon = 0;
    for wait in [1500, 3000, 6000, 12_000, 24_000, 30_000, 30_000] {
        let retry_at = Some(rig.now.wall + ms(wait));
        let State::Disconnected { retry_at: said, .. } = rig.connection.state() else {
            panic!("{:?}", rig.connection.state());
        };
        assert_eq!(said, &retry_at);
        rig.advance(wait - 1);
        assert_eq!(rig.attempts(), daemon + 1);
        rig.advance(1);
        daemon += 1;
        assert_eq!(rig.attempts(), daemon + 1);
        rig.close(daemon, Some(1006), "");
    }
    assert_eq!(
        rig.connection.last_error(),
        Some("Transport closed (code 1006)")
    );

    // Being taken in makes the next wait short again.
    rig.advance(30_000);
    rig.welcome(daemon + 1);
    rig.close(daemon + 1, None, "");
    rig.advance(1500);
    assert_eq!(rig.attempts(), daemon + 3);
}

#[test]
fn connecting_by_hand_takes_the_place_of_the_next_attempt() {
    for looks in [true, false] {
        let mut settings = settings();
        settings.retry = Retry {
            first: ms(1500),
            longest: ms(1500),
        };
        let mut rig = Rig::connected_with(settings, Pong::After(ms(0)));
        rig.close(0, Some(1001), "app resumed");
        if looks {
            rig.came_to_front();
        } else {
            rig.connect();
        }
        assert_eq!(rig.attempts(), 2);
        rig.welcome(1);
        rig.advance(1500);
        assert!(rig.is_connected());
        assert_eq!(rig.attempts(), 2);
    }
}

#[test]
fn a_pause_holds_the_next_attempt_back() {
    let mut rig = Rig::connected();
    rig.close(0, Some(1001), "app backgrounded");
    rig.connection.set_reconnects(false);
    rig.advance(1500);
    assert_eq!(rig.attempts(), 1);
    rig.connection.set_reconnects(true);
    rig.connect();
    assert_eq!(rig.attempts(), 2);
}

#[test]
fn the_user_does_not_wait_for_an_old_attempt() {
    let mut rig = Rig::new(settings());
    rig.connect();
    rig.advance(500);
    rig.came_to_front();
    assert_eq!(rig.attempts(), 1);
    rig.advance(4500);
    rig.came_to_front();
    assert_eq!(rig.attempts(), 2);
    assert_eq!(rig.closes(0), [(1001, "Stale connection attempt")]);
    rig.close(1, None, "network still waking");
    rig.advance(1499);
    assert_eq!(rig.attempts(), 2);
    rig.advance(1);
    rig.welcome(2);
    assert_eq!(rig.settled(), [&Ok(())]);
}

#[test]
fn the_waits_start_over_when_the_user_looks() {
    let mut rig = Rig::connected();
    rig.close(0, None, "network suspended");
    for retry in 0..4 {
        rig.advance(1500 << retry);
        rig.close(retry + 1, None, "network suspended");
    }
    rig.came_to_front();
    assert_eq!(rig.attempts(), 6);
    rig.close(5, None, "network still waking");
    rig.advance(1500);
    assert_eq!(rig.attempts(), 7);
}

#[test]
fn an_error_and_its_close_are_one_failure() {
    let mut rig = Rig::connected();
    rig.close(0, None, "connection lost");
    rig.advance(1500);
    rig.fail(1, Some("read ECONNRESET"));
    rig.close(1, None, "abnormal closure");
    assert_eq!(rig.connection.last_error(), Some("read ECONNRESET"));
    rig.advance(2999);
    assert_eq!(rig.attempts(), 2);
    rig.advance(1);
    assert_eq!(rig.attempts(), 3);
}

#[test]
fn an_error_without_a_reason_waits_for_one() {
    let mut rig = Rig::new(settings());
    rig.connect();
    rig.fail(0, None);
    assert_eq!(rig.connection.state(), &State::Connecting { failures: 0 });
    rig.close(0, Some(1006), "");
    assert_eq!(
        rig.connection.last_error(),
        Some("Transport closed (code 1006)")
    );

    let mut rig = Rig::new(settings());
    rig.connect();
    rig.fail(0, None);
    rig.advance(250);
    assert_eq!(rig.connection.last_error(), Some("Transport error"));
    assert!(matches!(rig.connection.state(), State::Disconnected { .. }));
}

#[test]
fn a_rejection_ends_the_attempts() {
    for (message, close, reason, about_password) in [
        (
            Some(json!({
                "type": "hello.rejected", "reason": "pairing_required",
                "accepts": ["invite"], "message": "Re-pair\nvia QR \u{202e}",
            })),
            (4401, "Pairing required"),
            "Connection refused (pairing_required)",
            false,
        ),
        (
            Some(json!({ "type": "hello.rejected", "reason": "password_required" })),
            (4401, "Password required"),
            "Password required",
            true,
        ),
        (
            None,
            (4003, "Incompatible protocol version"),
            "Incompatible protocol version",
            false,
        ),
    ] {
        let mut rig = Rig::new(settings());
        rig.connect();
        rig.open(0);
        if let Some(message) = message {
            rig.receive(0, Frame::Text(message.to_string()));
        }
        rig.close(0, Some(close.0), close.1);
        rig.advance(60_000);
        assert_eq!(rig.attempts(), 1);
        let [Err(Failure::Rejected(rejection))] = rig.settled()[..] else {
            panic!("{:?}", rig.effects);
        };
        assert_eq!(rejection.to_string(), reason);
        assert_eq!(rejection.is_about_password(), about_password);
        assert_eq!(rig.connection.rejection(), Some(rejection));
        assert_eq!(rig.connection.last_error(), Some(reason));
    }
}

#[test]
fn a_failure_to_encrypt_ends_the_attempts() {
    let mut rig = Rig::new(settings());
    rig.connect();
    rig.close(0, Some(4002), "");
    rig.advance(60_000);
    assert_eq!(rig.attempts(), 1);
    assert_eq!(
        rig.connection.last_error(),
        Some("Endpoint security handshake failed: protected mode unavailable")
    );
}

#[test]
fn a_connection_that_breaks_the_rules_is_closed() {
    let mut rig = Rig::connected();
    rig.receive(0, Frame::Binary(vec![0x31, 9, 0, 3, 65]));
    assert_eq!(rig.closes(0), [(4003, "Invalid frame transport")]);
    let before = rig.effects.len();
    rig.say(0, &server_info(&json!({})));
    assert_eq!(rig.effects.len(), before);
    rig.close(0, Some(4003), "Invalid frame transport");
    rig.advance(1500);
    assert_eq!(rig.attempts(), 2);
}

#[test]
fn what_cannot_be_read_does_not_end_the_connection() {
    let mut rig = Rig::connected();
    rig.receive(0, Frame::Text("not json".into()));
    assert!(rig.effects.is_empty());
    rig.say(0, &json!({ "type": "from_the_future", "payload": {} }));
    assert!(matches!(&rig.effects[..], [Effect::Unreadable(_)]));
    assert!(rig.is_connected());
}

#[test]
fn a_closed_client_stays_closed() {
    let mut rig = Rig::connected();
    rig.does(|connection, _| connection.close());
    rig.came_to_front();
    rig.connect();
    assert_eq!(rig.attempts(), 1);
    assert_eq!(rig.settled(), [&Err(Failure::Closed)]);
    assert_eq!(rig.connection.state(), &State::Closed);
}

#[test]
fn another_daemon_at_the_same_address_does_not_count() {
    let mut settings = settings();
    settings.server_id = Some("srv_other".into());
    let mut rig = Rig::new(settings);
    rig.connect();
    rig.welcome(0);
    assert!(!rig.is_connected() && rig.connection.server().is_none());
    let reason = "Connection resolved to srv_test, expected srv_other.";
    assert_eq!(rig.connection.last_error(), Some(reason));
    // The right one may come back.
    rig.advance(1500);
    assert_eq!(rig.attempts(), 2);
}

#[test]
fn another_daemon_counts_after_the_right_one_was_there() {
    let mut rig = Rig::new(settings());
    rig.connect();
    rig.welcome(0);
    rig.connection.expect("srv_other".into());
    rig.close(0, Some(1006), "");
    rig.advance(1500);
    rig.welcome(1);
    assert!(rig.is_connected());
    // Unless the daemon refused the app in between.
    rig.close(1, Some(1006), "");
    rig.advance(1500);
    rig.open(2);
    let refusal = json!({ "type": "hello.rejected", "reason": "password_required" });
    rig.receive(2, Frame::Text(refusal.to_string()));
    rig.close(2, Some(4401), "Password required");
    rig.connect();
    rig.welcome(3);
    assert!(!rig.is_connected());
}
