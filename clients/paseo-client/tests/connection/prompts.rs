//! Prompts and files, up to the messages that take them to the daemon.

use paseo_client::chat::Picture;
use paseo_client::connection::QuestionId;
use paseo_client::frames::Frame;
use paseo_client::prompts::{self, Draft, Message, Pictures, Switch, When};
use paseo_client::upload::File;
use paseo_client::{Effect, Failure, download};
use paseo_protocol::ActiveTurnBehavior;
use serde_json::{Value, json};

use crate::support::Rig;

fn upload(rig: &mut Rig, name: &str, size: usize) -> QuestionId {
    let file = File {
        name: name.into(),
        mime: "text/plain".into(),
        bytes: (0..size).map(|at| at as u8).collect(),
    };
    let mut id = None;
    rig.does(|connection, now| id = Some(connection.upload(now, &file)));
    id.unwrap()
}

/// Reads a frame: its kind, whom it belongs to and what it has.
fn read(frame: &[u8]) -> (u8, &str, &[u8]) {
    let end = 2 + usize::from(frame[1]);
    let request = std::str::from_utf8(&frame[2..end]).unwrap();
    (frame[0], request, &frame[end..])
}

fn why(answer: Option<&Result<impl Sized, Failure>>) -> String {
    match answer {
        Some(Err(failure)) => failure.to_string(),
        Some(Ok(_)) => "a good answer".into(),
        None => "no answer".into(),
    }
}

#[test]
fn a_file_goes_in_pieces_one_after_the_other() {
    let mut rig = Rig::connected();
    upload(&mut rig, "first", 300_000);
    let first = rig.asked(0).clone();
    assert_eq!(
        (&first["type"], &first["size"]),
        (&json!("file.upload.request"), &json!(300_000))
    );
    upload(&mut rig, "second", 0);
    let second = rig.asked(0).clone();
    while rig.connection.has_piece() {
        rig.does(|connection, now| connection.send_piece(now));
    }

    let frames: Vec<_> = rig.sent_bytes.iter().map(|(_, one)| read(one)).collect();
    let kinds: Vec<_> = frames.iter().map(|(kind, ..)| *kind).collect();
    assert_eq!(kinds, [0x10, 0x11, 0x11, 0x11, 0x12, 0x10, 0x12]);
    assert!(
        frames[..5]
            .iter()
            .all(|(_, of, _)| first["requestId"] == *of)
    );
    assert!(
        frames[5..]
            .iter()
            .all(|(_, of, _)| second["requestId"] == *of)
    );

    let (length, about) = frames[0].2.split_at(2);
    assert_eq!(
        usize::from(u16::from_be_bytes([length[0], length[1]])),
        about.len()
    );
    assert_eq!(
        serde_json::from_slice::<Value>(about).unwrap(),
        json!({
            "mime": "text/plain", "size": 300_000, "encoding": "binary",
            "modifiedAt": first["modifiedAt"], "fileName": "first",
        })
    );
    let sizes: Vec<_> = frames[1..4].iter().map(|(.., bytes)| bytes.len()).collect();
    assert_eq!(sizes, [131_072, 131_072, 37_856]);
    let bytes = frames[1..4].iter().flat_map(|(.., bytes)| bytes.iter());
    assert!(bytes.enumerate().all(|(at, byte)| *byte == at as u8));
}

#[test]
fn the_daemon_has_a_minute_once_it_has_the_whole_file() {
    let mut rig = Rig::connected();
    let id = upload(&mut rig, "slow", 10);
    rig.advance(600_000);
    assert!(rig.answer(id).is_none());
    while rig.connection.has_piece() {
        rig.does(|connection, now| connection.send_piece(now));
    }
    rig.advance(59_999);
    assert!(rig.answer(id).is_none());
    rig.advance(1);
    assert_eq!(
        why(rig.answer(id)),
        "No response to file.upload.request after 60000ms"
    );
}

#[test]
fn a_file_stops_with_its_connection() {
    let mut rig = Rig::connected();
    let id = upload(&mut rig, "lost", 300_000);
    rig.does(|connection, now| connection.send_piece(now));
    rig.close(0, None, "");
    assert!(matches!(rig.answer(id), Some(Err(_))));
    assert!(!rig.connection.has_piece());
}

#[test]
fn a_name_can_be_too_long() {
    let mut rig = Rig::connected();
    let id = upload(&mut rig, &"n".repeat(70_000), 1);
    assert_eq!(why(rig.answer(id)), "FileBegin metadata is too long");
    assert!(!rig.connection.has_piece());
}

/// The message for a draft, with a daemon that can do this.
fn message(features: &Value, draft: Draft, when: When) -> Result<Value, String> {
    let mut rig = Rig::connected();
    let info = json!({
        "type": "status",
        "payload": { "status": "server_info", "serverId": "srv_test", "features": features },
    });
    rig.say(0, &info);
    let server = rig.connection.server();
    let pictures = match prompts::keeps_pictures(server) {
        true => Pictures::Kept(vec![]),
        false => prompts::within(&draft.pictures),
    };
    let message = draft.message("a", "m", when, pictures, server);
    match message.map_err(|failure| failure.to_string())? {
        Message::Prompt(message) => Ok(serde_json::to_value(message).unwrap()),
        Message::Switch(message) => Ok(serde_json::to_value(message).unwrap()),
    }
}

const NOW: When = When::Now(ActiveTurnBehavior::Steer);

#[test]
fn an_old_daemon_gets_pictures_within_the_prompt() {
    let draft = Draft {
        text: "look".into(),
        pictures: vec![Picture {
            id: "p".into(),
            name: None,
            mime: "image/png".into(),
            bytes: [1, 2, 3].into(),
        }],
        ..Draft::default()
    };
    assert_eq!(
        message(&json!({}), draft, NOW).unwrap(),
        json!({
            "type": "send_agent_message_request", "requestId": "", "agentId": "a", "text": "look",
            "messageId": "m", "activeTurnBehavior": "steer", "attachments": [],
            "images": [{ "data": "AQID", "mimeType": "image/png" }],
        })
    );
}

#[test]
fn a_prompt_can_go_to_another_provider() {
    let draft = Draft {
        text: "go on".into(),
        switch: Some(Switch {
            provider: "codex".into(),
            model: Some("large".into()),
            ..Switch::default()
        }),
        ..Draft::default()
    };
    let switching = json!({ "providerSwitching": true, "agentMessageQueue": true });
    let wanted = json!({
        "type": "agent.provider.switch.request", "requestId": "", "agentId": "a",
        "provider": "codex", "model": "large", "modeId": null, "thinkingOptionId": null,
        "text": "go on", "messageId": "m", "attachments": [],
    });
    assert_eq!(message(&switching, draft.clone(), NOW).unwrap(), wanted);
    let later = message(&switching, draft.clone(), When::Later).unwrap();
    assert_eq!(later["activeTurnBehavior"], "queue");

    assert_eq!(
        message(&json!({}), draft.clone(), NOW).unwrap_err(),
        "Update the Paseo host to switch providers in an existing chat."
    );
    let no_queue = json!({ "providerSwitching": true });
    assert_eq!(
        message(&no_queue, draft, When::Later).unwrap_err(),
        "Update the host to view or manage an agent's message queue."
    );
}

#[test]
fn an_old_daemon_cannot_queue_what_the_user_says() {
    let draft = Draft {
        text: "later".into(),
        ..Draft::default()
    };
    assert_eq!(
        message(&json!({ "agentMessageQueue": true }), draft, When::Later).unwrap_err(),
        "Update the Paseo host to queue a message behind a running turn without an agent sender."
    );
}

#[test]
fn a_file_has_a_largest_size() {
    let file = |size| File {
        name: "big.zip".into(),
        mime: "application/zip".into(),
        bytes: vec![0; size].into(),
    };
    assert_eq!(prompts::check_size(&file(50 * 1024 * 1024)), Ok(()));
    assert_eq!(
        prompts::check_size(&file(50 * 1024 * 1024 + 1))
            .unwrap_err()
            .to_string(),
        "big.zip is too large (max 50MB)"
    );
}

#[test]
fn times_go_out_as_the_daemon_writes_them() {
    let mut rig = Rig::connected();
    let wall = rig.now.wall;
    upload(&mut rig, "now", 1);
    let said = rig.asked(0)["modifiedAt"].as_str().unwrap();
    let time = paseo_client::chat::Time::parse(said).unwrap();
    assert_eq!(time, paseo_client::chat::Time::from(wall));
}

/// Asks for a file, and gives the ID of the request and how the daemon would begin to send it.
fn download(rig: &mut Rig, size: usize) -> (QuestionId, String) {
    let asked = download::request(None, "/a.png").unwrap();
    let mut id = None;
    rig.does(|connection, now| id = Some(connection.ask(now, asked)));
    let request = rig.asked(0)["requestId"].as_str().unwrap().to_owned();
    let about =
        json!({ "mime": "image/png", "size": size, "encoding": "binary", "modifiedAt": "" });
    let about = about.to_string();
    let length = u16::try_from(about.len()).unwrap().to_be_bytes();
    say_piece(rig, 0x10, &request, &[&length, about.as_bytes()].concat());
    (id.unwrap(), request)
}

fn say_piece(rig: &mut Rig, kind: u8, request: &str, content: &[u8]) {
    let length = u8::try_from(request.len()).unwrap();
    let bytes = [&[kind, length], request.as_bytes(), content].concat();
    rig.receive(0, Frame::Binary(bytes));
}

fn file(rig: &Rig, id: QuestionId) -> Option<&File> {
    rig.effects.iter().find_map(|effect| match effect {
        Effect::File(own, file) if *own == id => Some(file),
        _ => None,
    })
}

#[test]
fn a_file_comes_in_pieces_and_is_its_own_answer() {
    let mut rig = Rig::connected();
    let (first, one) = download(&mut rig, 5);
    let (second, two) = download(&mut rig, 1);
    say_piece(&mut rig, 0x11, &one, b"hel");
    say_piece(&mut rig, 0x11, &two, b"2");
    say_piece(&mut rig, 0x11, &one, b"lo");
    assert!(file(&rig, first).is_none());
    say_piece(&mut rig, 0x12, &one, b"");
    say_piece(&mut rig, 0x12, &two, b"");
    let read = file(&rig, first).unwrap();
    assert_eq!((&*read.mime, &*read.bytes), ("image/png", &b"hello"[..]));
    assert_eq!(&*file(&rig, second).unwrap().bytes, b"2");
    // Nobody else hears of the pieces, except of those that nobody asked for.
    let is_bytes = |effect: &&Effect| matches!(effect, Effect::Bytes(_));
    assert_eq!(rig.effects.iter().filter(is_bytes).count(), 0);
    say_piece(&mut rig, 0x11, "other", b"?");
    assert_eq!(rig.effects.iter().filter(is_bytes).count(), 1);
}

#[test]
fn a_file_with_a_missing_piece_is_none() {
    let mut rig = Rig::connected();
    let (id, request) = download(&mut rig, 5);
    say_piece(&mut rig, 0x11, &request, b"hel");
    say_piece(&mut rig, 0x12, &request, b"");
    assert_eq!(
        why(rig.answer(id)),
        "Response validation failed for file_explorer_response"
    );
}
