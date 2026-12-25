//! Requests and subscriptions. The cases come from Paseo's own tests of its client.

use crate::support::{Pong, Rig, ms, settings};
use paseo_client::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use paseo_client::questions::{Failure, Question};
use paseo_protocol::{
    AgentPermissionResponseMessage, HostsListRequest, HostsListRequestType, SessionInboundMessage,
};
use serde_json::{Value, json};

fn question() -> Question {
    HostsListRequest {
        r#type: HostsListRequestType::HostsListRequest,
        request_id: String::new(),
        observe: Some(true),
    }
    .into()
}

fn ask(rig: &mut Rig) -> QuestionId {
    let mut id = None;
    rig.does(|connection, now| id = Some(connection.ask(now, question())));
    id.unwrap()
}

fn subscribe(rig: &mut Rig) -> SubscriptionId {
    let mut id = None;
    rig.does(|connection, now| id = Some(connection.subscribe(now, question())));
    id.unwrap()
}

/// Answers the last request.
fn grant(rig: &mut Rig, daemon: usize, name: &str) {
    let request = rig.asked(daemon)["requestId"].clone();
    rig.say(daemon, &answer(&request, name));
}

fn answer(request: &Value, name: &str) -> Value {
    json!({
        "type": "hosts.list.response",
        "payload": { "requestId": request, "subscriptionId": name, "directory": directory() },
    })
}

fn directory() -> Value {
    json!({ "self": { "serverId": "srv_test", "label": "Test" }, "hosts": [] })
}

fn update(name: &str) -> Value {
    json!({
        "type": "hosts.changed",
        "payload": { "subscriptionId": name, "directory": directory() },
    })
}

fn refusal(request: &Value) -> Value {
    json!({
        "type": "rpc_error",
        "payload": {
            "requestId": request, "requestType": "hosts.list.request",
            "error": "not now", "code": "busy",
        },
    })
}

fn released(request: &str, name: &str) -> Value {
    json!({
        "type": "subscription.release.response",
        "payload": { "requestId": request, "subscriptionId": name },
    })
}

/// What came for a subscription: s for a snapshot, u for an update, r for a refusal.
fn story(rig: &Rig, id: SubscriptionId) -> String {
    let own = rig.effects.iter().filter_map(|effect| match effect {
        Effect::Snapshot(of, _) if *of == id => Some('s'),
        Effect::Update(of, _) if *of == id => Some('u'),
        Effect::Refused(of, _) if *of == id => Some('r'),
        _ => None,
    });
    own.collect()
}

#[test]
fn an_answer_goes_to_its_request() {
    let mut rig = Rig::connected();
    let (first, second) = (ask(&mut rig), ask(&mut rig));
    rig.say(0, &answer(&json!("q2"), "s"));
    assert!(rig.answer(first).is_none());
    assert!(matches!(rig.answer(second), Some(Ok(_))));
    rig.say(0, &refusal(&json!("q1")));
    let refused = Failure::Refused {
        error: "not now".into(),
        code: Some("busy".into()),
        request: Some("hosts.list.request".into()),
        in_answer: false,
    };
    assert_eq!(rig.answer(first), Some(&Err(refused)));
}

#[test]
fn what_the_agent_asked_is_answered_under_its_own_id() {
    let mut rig = Rig::connected();
    let allow = json!({ "behavior": "allow" });
    let message: AgentPermissionResponseMessage = serde_json::from_value(json!({
        "type": "agent_permission_response", "agentId": "a", "requestId": "asked",
        "response": allow,
    }))
    .unwrap();
    let send = |rig: &mut Rig| {
        let mut id = None;
        rig.does(|connection, now| id = Some(connection.ask(now, message.clone())));
        id.unwrap()
    };
    let id = send(&mut rig);
    assert_eq!(rig.asked(0)["requestId"], "asked");
    let resolved = |request: &str| {
        json!({
            "type": "agent_permission_resolved",
            "payload": { "agentId": "a", "requestId": request, "resolution": allow },
        })
    };
    rig.say(0, &resolved("another"));
    assert!(rig.answer(id).is_none());
    rig.say(0, &resolved("asked"));
    assert!(matches!(rig.answer(id), Some(Ok(_))));

    let id = send(&mut rig);
    rig.advance(15_000);
    assert!(matches!(rig.answer(id), Some(Err(Failure::TimedOut(_)))));
}

#[test]
fn an_answer_that_cannot_be_read_ends_the_wait() {
    let mut rig = Rig::connected();
    let id = ask(&mut rig);
    let broken = json!({
        "type": "hosts.list.response", "payload": { "requestId": "q1", "directory": 7 },
    });
    rig.say(0, &broken);
    let failure = Failure::Broken("hosts.list.response".into());
    assert_eq!(rig.answer(id), Some(&Err(failure)));
    assert!(rig.is_connected());
}

#[test]
fn a_request_waits_for_a_minute() {
    let mut rig = Rig::connected();
    let id = ask(&mut rig);
    rig.advance(59_999);
    assert!(rig.answer(id).is_none());
    rig.advance(1);
    let Some(Err(failure)) = rig.answer(id) else {
        panic!("still waits");
    };
    let expected = "No response to hosts.list.request after 60000ms";
    assert_eq!(failure.to_string(), expected);
    assert!(rig.is_connected());
}

#[test]
fn a_request_waits_for_the_connection_for_a_minute() {
    let mut settings = settings();
    settings.connect_patience = ms(120_000);
    let mut rig = Rig::new(settings);
    rig.connect();
    let mut patient = question();
    patient.patience = None;
    let mut id = None;
    rig.does(|connection, now| id = Some(connection.ask(now, patient)));
    rig.advance(60_000);
    let Some(Err(failure)) = rig.answer(id.unwrap()) else {
        panic!("still waits");
    };
    let expected = "Timed out waiting for connection to send message";
    assert_eq!(failure.to_string(), expected);
}

#[test]
fn requests_wait_for_the_connection_but_not_for_the_next_attempt() {
    let mut rig = Rig::new(settings());
    rig.connect();
    let queued = ask(&mut rig);
    rig.advance(5000);
    rig.came_to_front();
    assert!(rig.sent.is_empty());
    rig.welcome(1);
    assert_eq!(rig.asked(1)["requestId"], "q1");
    rig.say(1, &answer(&json!("q1"), "s"));
    assert!(matches!(rig.answer(queued), Some(Ok(_))));

    rig.close(1, None, "gone");
    let late = ask(&mut rig);
    let failure = Failure::Lost {
        reason: "Transport not connected".into(),
        sent: false,
    };
    assert_eq!(rig.answer(late), Some(&Err(failure)));
}

#[test]
fn a_loss_tells_whether_a_request_may_have_been_done() {
    let lost = |sent| {
        Err(Failure::Lost {
            reason: "gone".into(),
            sent,
        })
    };
    let mut rig = Rig::connected();
    let sent = ask(&mut rig);
    rig.close(0, None, "gone");
    assert_eq!(rig.answer(sent), Some(&lost(true)));
    rig.advance(1500);
    let queued = ask(&mut rig);
    rig.close(1, None, "gone");
    assert_eq!(rig.answer(queued), Some(&lost(false)));
    rig.sent.clear();
    rig.advance(3000);
    rig.welcome(2);
    assert_eq!(rig.sent.len(), 1, "only the hello, never a request again");
}

#[test]
fn a_message_without_an_answer_needs_a_connection() {
    let message: SessionInboundMessage = serde_json::from_value(json!({
        "type": "register_push_token", "token": "t",
    }))
    .unwrap();
    let mut rig = Rig::new(settings());
    let failure = rig.connection.tell(message.clone()).unwrap_err();
    assert_eq!(
        failure.to_string(),
        "Transport not connected (status: idle)"
    );
    rig.connect();
    rig.welcome(0);
    rig.does(|connection, _| connection.tell(message).unwrap());
    assert_eq!(rig.asked(0)["type"], "register_push_token");
}

#[test]
fn a_subscription_lives_on_in_the_next_connection() {
    let mut rig = Rig::new(settings());
    let kept = subscribe(&mut rig);
    rig.connect();
    rig.welcome(0);
    grant(&mut rig, 0, "first");
    rig.say(0, &update("first"));
    rig.say(0, &update("of somebody else"));
    assert_eq!(story(&rig, kept), "su");

    let dropped = subscribe(&mut rig);
    grant(&mut rig, 0, "second");
    rig.does(|connection, now| connection.unsubscribe(now, dropped));
    let release = json!({
        "type": "subscription.release.request", "requestId": "q3", "subscriptionId": "second",
    });
    assert_eq!(rig.asked(0), &release);
    rig.say(0, &released("q3", "second"));
    rig.say(0, &update("second"));
    assert_eq!(story(&rig, dropped), "s");

    rig.close(0, None, "gone");
    rig.advance(1500);
    rig.sent.clear();
    rig.welcome(1);
    assert_eq!(
        rig.sent.len(),
        2,
        "the hello, and only what is still wanted"
    );
    grant(&mut rig, 1, "third");
    rig.say(1, &update("first"));
    rig.say(1, &update("third"));
    assert_eq!(story(&rig, kept), "susu");
}

#[test]
fn a_subscription_ended_before_it_began_is_released() {
    let mut rig = Rig::connected();
    let id = subscribe(&mut rig);
    rig.does(|connection, now| connection.unsubscribe(now, id));
    assert_eq!(rig.sent.len(), 1);
    grant(&mut rig, 0, "s");
    assert_eq!(rig.asked(0)["subscriptionId"], "s");
    assert_eq!(story(&rig, id), "");
    rig.say(0, &released("q2", "s"));

    // If the connection goes first, there is nothing to release.
    let id = subscribe(&mut rig);
    rig.does(|connection, now| connection.unsubscribe(now, id));
    rig.close(0, None, "gone");
    rig.advance(1500);
    rig.sent.clear();
    rig.welcome(1);
    assert_eq!(rig.sent.len(), 1);
}

#[test]
fn a_refused_subscription_is_not_asked_again() {
    let mut rig = Rig::connected();
    let id = subscribe(&mut rig);
    rig.say(0, &refusal(&json!("q1")));
    assert_eq!(story(&rig, id), "r");
    assert!(rig.is_connected());
    rig.close(0, None, "gone");
    rig.advance(1500);
    rig.sent.clear();
    rig.welcome(1);
    assert_eq!(rig.sent.len(), 1);
}

#[test]
fn a_new_connection_clears_up_what_the_daemon_may_have_granted() {
    let without_name = json!({
        "type": "hosts.list.response",
        "payload": { "requestId": "q1", "directory": directory() },
    });
    let acts: [fn(&mut Rig, &Value); 2] =
        [|rig, _| rig.advance(60_000), |rig, said| rig.say(0, said)];
    for act in acts {
        let mut rig = Rig::connected();
        let id = subscribe(&mut rig);
        act(&mut rig, &without_name);
        assert_eq!(story(&rig, id), "r");
        assert_eq!(rig.closes(0), [(1001, "Subscription request failed")]);
        rig.advance(1500);
        rig.sent.clear();
        rig.welcome(1);
        assert_eq!(rig.sent.len(), 1);
    }
}

#[test]
fn a_release_that_fails_starts_over() {
    let mut rig = Rig::connected();
    let id = subscribe(&mut rig);
    grant(&mut rig, 0, "s");
    rig.does(|connection, now| connection.unsubscribe(now, id));
    rig.say(0, &refusal(&json!("q2")));
    assert_eq!(rig.closes(0), [(1001, "Subscription release failed")]);
    assert!(matches!(rig.connection.state(), State::Disconnected { .. }));
}

#[test]
fn a_request_that_is_too_large_only_fails_itself() {
    let mut rig = Rig::connected_with(settings(), Pong::After(ms(0)));
    let failure = rig.connection.send_bytes(vec![0; 101 * 1024 * 1024]);
    let expected = "Message is too large to send (101.0 MiB). The limit is 100.0 MiB, so send fewer or smaller attachments.";
    assert_eq!(failure.unwrap_err().to_string(), expected);
    assert!(rig.is_connected());
}

#[test]
fn closing_fails_what_waits() {
    let mut rig = Rig::connected();
    let id = ask(&mut rig);
    rig.does(|connection: &mut Connection, _| connection.close());
    assert_eq!(rig.answer(id), Some(&Err(Failure::Closed)));
}
