use paseo_core::timeline::ToolStatus;

use super::*;

fn conversation() -> Conversation {
    with_model("claude-opus-5-6")
}

fn with_model(model: &str) -> Conversation {
    Conversation::new(Start {
        cwd: "/w".into(),
        mode: "default".into(),
        model: model.into(),
        version: None,
        folder: "/c".into(),
        metadata: Conversation::metadata("/w", "claude-opus-5-6", None),
        instructions: Instructions::new(["", ""], &Map::new()),
        session: None,
        earlier: Replayed::default(),
    })
}

#[test]
fn claude_names_the_model_if_nobody_chose_one() {
    let mut conversation = with_model("");
    conversation.begin("t1");
    let want = [
        "t1: saved s1",
        "t1: model claude-opus-5-6 2",
        "t1: fact runtimeModel",
    ];
    assert_eq!(short(&conversation.message(&init())), want);
    assert_eq!(short(&conversation.message(&init())), Vec::<String>::new());
}

fn init() -> Value {
    json!({ "type": "system", "subtype": "init", "session_id": "s1", "model": "claude-opus-5-6",
            "permissionMode": "default" })
}

fn says(id: &str, text: &str) -> Value {
    json!({ "type": "assistant", "uuid": format!("u-{id}"), "session_id": "s1",
            "message": { "id": id, "content": [{ "type": "text", "text": text }] } })
}

fn calls(id: &str) -> Value {
    let input = json!({ "command": "ls" });
    let call = json!({ "type": "tool_use", "id": id, "name": "Bash", "input": input });
    json!({ "type": "assistant", "message": { "id": "m", "content": [call] } })
}

fn result(more: Value) -> Value {
    let mut result = json!({ "type": "result", "subtype": "success", "result": "",
                             "usage": { "input_tokens": 1, "output_tokens": 1 } });
    if let (Some(result), Value::Object(more)) = (result.as_object_mut(), more) {
        result.extend(more);
    }
    result
}

fn failed(error: &str) -> Value {
    result(json!({ "subtype": "error_during_execution", "errors": [error] }))
}

/// Short names for what happened, each with its turn.
fn short(events: &[Event]) -> Vec<String> {
    let name = |event: &Event| {
        let what = match &event.what {
            What::Began => "began".into(),
            What::Saved(saved) => format!("saved {}", saved.id),
            What::Remembered(saved) => format!("remembered {}", saved.id),
            What::Item(Item::AssistantMessage { text, .. }) => format!("says {text}"),
            What::Item(Item::UserMessage { text, .. }) => format!("user {text}"),
            What::Named { name, .. } => format!("named {name}"),
            What::Item(Item::ToolCall(call)) => format!("{} {:?}", call.name, call.status),
            What::Item(item) => item.kind().into(),
            What::Used(_) => "used".into(),
            What::Measured(_) => "measured".into(),
            What::Mode(mode) => format!("mode {mode}"),
            What::Modes(modes) => format!("modes {}", modes.len()),
            What::Thinking(level) => format!("thinking {level:?}"),
            What::Model { id, settings } => format!("model {id} {}", settings.len()),
            What::Options(options) => format!("options {}", options.len()),
            What::Fact { name, .. } => format!("fact {name}"),
            What::Background(Some(all)) => format!("background {}", all.len()),
            What::Background(None) => "no background".into(),
            What::Subagent(change) => format!("subagent {}", change.id()),
            What::Asked(request) => format!("asked {}", request.name),
            What::Answered { answer, .. } => match answer {
                Answer::Allow { .. } => "allowed".into(),
                Answer::Deny { .. } => "denied".into(),
            },
            What::Ended(Outcome::Completed { .. }) => "completed".into(),
            What::Ended(Outcome::Failed { error, .. }) => format!("failed {error}"),
            What::Ended(Outcome::Canceled { .. }) => "canceled".into(),
        };
        let turn = if event.turn.starts_with("autonomous") {
            "own"
        } else {
            &event.turn
        };
        format!("{turn}: {what}")
    };
    events.iter().map(name).collect()
}

/// In the middle of the turn "a".
fn running() -> Conversation {
    let mut conversation = conversation();
    conversation.begin("a");
    conversation.message(&init());
    conversation
}

fn ask(conversation: &mut Conversation, id: &str, tool: &str, input: &Value) -> Option<Value> {
    let options = json!({ "toolUseID": "t1", "decisionReasonType": "mode" });
    let (events, reply) = conversation.asked(Ask {
        id,
        tool,
        input,
        options: &options,
    });
    assert_eq!(
        events.is_empty(),
        reply.is_some() && conversation.mode() == BYPASS
    );
    reply
}

#[test]
fn a_turn_runs_from_the_message_to_the_result() {
    let mut conversation = conversation();
    assert_eq!(conversation.begin("a"), []);
    let events = conversation.message(&init());
    assert_eq!(short(&events), ["a: saved s1", "a: fact runtimeModel"]);
    assert_eq!(
        short(&conversation.message(&says("m1", "Hi"))),
        ["a: says Hi"]
    );
    let ended = conversation.message(&result(json!({})));
    assert_eq!(short(&ended), ["a: completed", ": measured"]);
    assert_eq!(conversation.message(&result(json!({}))), []);
}

#[test]
fn a_stopped_turns_result_does_not_end_the_next_one() {
    let mut conversation = running();
    conversation.message(&calls("t1"));
    let events = conversation.cancel("a").unwrap();
    assert_eq!(short(&events), ["a: Bash Canceled", "a: canceled"]);
    assert!(conversation.cancel("a").is_none());
    conversation.begin("b");
    assert_eq!(conversation.message(&failed("Request was aborted.")), []);
    conversation.message(&init());
    let ended = conversation.message(&failed("Broken with code 7"));
    assert_eq!(short(&ended), ["b: used", "b: failed Broken with code 7"]);
    let What::Ended(Outcome::Failed { code, .. }) = &ended[1].what else {
        panic!("not a failure");
    };
    assert_eq!(code.as_deref(), Some("7"));
}

#[test]
fn an_error_reply_becomes_the_error_of_the_turn() {
    let mut conversation = running();
    let mut reply = says("m1", "API Error: 529");
    reply["error"] = "overloaded".into();
    assert_eq!(conversation.message(&reply), []);
    let ended = conversation.message(&result(json!({ "is_error": true })));
    assert_eq!(
        short(&ended),
        ["a: used", "a: failed API Error: 529", ": measured"]
    );

    conversation.begin("b");
    conversation.message(&reply_with(&reply, "m2"));
    let events = conversation.message(&says("m3", "Better"));
    assert_eq!(short(&events), ["b: says API Error: 529", "b: says Better"]);
}

fn reply_with(reply: &Value, id: &str) -> Value {
    let mut reply = reply.clone();
    reply["message"]["id"] = id.into();
    reply["uuid"] = id.into();
    reply
}

#[test]
fn a_command_that_ends_begins_a_turn_of_its_own() {
    let mut conversation = running();
    conversation.message(&result(json!({})));
    let notice = json!({ "type": "system", "subtype": "task_notification", "task_id": "b1",
                         "uuid": "n1", "status": "completed", "summary": "Done" });
    let announced = conversation.message(&notice);
    assert_eq!(short(&announced), ["own: task_notification Completed"]);
    let began = conversation.message(&init());
    assert_eq!(short(&began), ["own: began"]);
    assert_eq!(began[0].turn, announced[0].turn);
    let idle = json!({ "type": "system", "subtype": "session_state_changed", "state": "idle" });
    assert_eq!(short(&conversation.message(&idle)), ["own: completed"]);

    conversation.message(&init());
    assert_eq!(short(&conversation.begin("b")), ["own: completed"]);
    // This one belongs to the user.
    assert_eq!(conversation.message(&idle), []);
}

#[test]
fn a_message_answers_the_requests_that_wait() {
    let mut conversation = running();
    let input = json!({ "command": "ls" });
    assert_eq!(ask(&mut conversation, "p1", "Bash", &input), None);
    let (events, replies) = conversation.steer("m1".into());
    assert_eq!(short(&events), ["a: Bash Failed", "a: denied"]);
    assert_eq!(replies[0].1["message"], REPLACED_BY_MESSAGE);
    // Claude asks again before it has read the message.
    assert!(ask(&mut conversation, "p2", "Bash", &input).is_some());
    let read = json!({ "type": "command_lifecycle", "command_uuid": "m1", "state": "started" });
    conversation.message(&read);
    assert_eq!(ask(&mut conversation, "p3", "Bash", &input), None);
}

#[test]
fn a_stop_takes_back_only_what_claude_has_not_read() {
    let mut conversation = running();
    conversation.steer("read".into());
    conversation.steer("unread".into());
    let read = json!({ "type": "command_lifecycle", "command_uuid": "read", "state": "started" });
    conversation.message(&read);
    assert!(conversation.cancel("a").is_some());
    assert_eq!(conversation.taken_back(), ["unread"]);
    assert_eq!(conversation.taken_back(), [""; 0]);
}

#[test]
fn an_approved_plan_changes_the_mode() {
    let mut conversation = running();
    let status = |mode: &str| {
        json!({ "type": "system", "subtype": "status",
                                      "permissionMode": mode })
    };
    conversation.message(&status("auto"));
    assert_eq!(
        short(&conversation.message(&status("plan"))),
        ["a: mode plan"]
    );
    ask(
        &mut conversation,
        "p1",
        "ExitPlanMode",
        &json!({ "plan": "Do it" }),
    );
    let answer = Answer::Allow {
        selected_action_id: Some("implement_resume".into()),
        updated_input: None,
        updated_permissions: None,
    };
    assert_eq!(
        conversation.check("p1", &answer).unwrap().as_deref(),
        Some("auto")
    );
    let (events, reply) = conversation.answer("p1", &answer).unwrap();
    assert_eq!(short(&events), ["a: plan_approval Completed", "a: allowed"]);
    assert_eq!(reply["behavior"], "allow");
    let again = conversation.answer("p1", &answer).unwrap_err();
    assert_eq!(again, "No pending permission request with id 'p1'");
}

#[test]
fn a_refusal_shows_at_once_and_stopping_refuses_the_rest() {
    let mut conversation = running();
    conversation.message(&calls("t1"));
    let input = json!({ "command": "ls" });
    ask(&mut conversation, "p1", "Bash", &input);
    let (events, _) = conversation
        .answer("p1", &Answer::too_late("not today"))
        .unwrap();
    let What::Item(Item::ToolCall(call)) = &events[0].what else {
        panic!("not a call");
    };
    assert_eq!((&*call.call_id, call.status), ("t1", ToolStatus::Failed));
    assert_eq!(call.error, Some(json!({ "message": "not today" })));
    ask(&mut conversation, "p2", "Bash", &input);
    let events = conversation.cancel("a").unwrap();
    assert_eq!(
        short(&events),
        ["a: denied", "a: Bash Canceled", "a: canceled"]
    );
    assert_eq!(conversation.withdrawn("p2"), None);
}

#[test]
fn the_mode_without_questions_asks_nothing() {
    let mut conversation = running();
    conversation.changed_mode(BYPASS);
    let reply = ask(&mut conversation, "p1", "Bash", &json!({ "command": "ls" }));
    assert_eq!(reply.unwrap()["behavior"], "allow");
}

#[test]
fn an_answer_without_the_model_is_shown() {
    let mut conversation = running();
    let answer = json!({ "uuid": "r1", "result": "Unknown command: /x",
                         "usage": { "input_tokens": 0, "output_tokens": 0 } });
    let events = conversation.message(&result(answer.clone()));
    assert_eq!(
        short(&events),
        ["a: says Unknown command: /x", "a: completed"]
    );
    conversation.begin("b");
    conversation.message(&says("m1", "Said"));
    assert_eq!(
        short(&conversation.message(&result(answer))),
        ["b: completed"]
    );
}

#[test]
fn a_lost_conversation_says_where_it_was_looked_for() {
    let mut conversation = running();
    conversation.message(&result(json!({})));
    conversation.begin("b");
    let sign = "No conversation found with session ID: s1";
    let events = conversation.message(&failed(sign));
    let shown = short(&events);
    assert!(
        shown[1].starts_with(&format!("b: failed {sign} (Claude config dir: ")),
        "{shown:?}"
    );
    assert!(conversation.is_missing());
    conversation.restarts();
    assert_eq!(conversation.session(), Some("s1"));
}

#[test]
fn an_end_in_the_middle_of_a_turn_is_a_failure() {
    let mut conversation = running();
    let events = conversation.lost(None, "");
    assert_eq!(
        short(&events),
        ["a: failed Claude stream ended before terminal result"]
    );
    assert_eq!(conversation.lost(None, ""), []);
    let events = conversation.lost(Some("Claude Code process exited with code 1"), "");
    assert!(short(&events)[0].starts_with(": failed Claude stopped unexpectedly (exit code 1)."));
}

#[test]
fn the_last_words_of_the_program_are_details_and_not_the_error() {
    let ended = "Claude Code process exited with code 1";
    let sign = "No conversation found with session ID: s1";
    let failure = |words: &str| {
        let mut conversation = running();
        conversation.message(&result(json!({})));
        conversation.begin("b");
        let mut events = conversation.lost(Some(ended), words);
        let Some(What::Ended(Outcome::Failed {
            error,
            code,
            details,
        })) = events.pop().map(|event| event.what)
        else {
            panic!("it did not fail");
        };
        assert_eq!(code.as_deref(), Some("1"));
        (error, details)
    };
    let details = Some("Not available".into());
    assert_eq!(failure(" Not available\n"), (ended.into(), details));
    assert_eq!(failure(""), (ended.into(), None));
    let (error, details) = failure(sign);
    assert!(error.starts_with(&format!("{sign} (Claude config dir: ")));
    assert_eq!(details, None);
    let (_, details) = failure(&format!("A warning\n{sign}\n"));
    assert_eq!(details.as_deref(), Some("A warning"));
}

#[test]
fn a_helpers_words_and_repeated_messages_are_no_part_of_the_conversation() {
    let mut conversation = running();
    let mut inside = says("m1", "Inside");
    inside["parent_tool_use_id"] = "t1".into();
    let events = conversation.message(&inside);
    assert_eq!(short(&events), ["a: subagent t1", "a: subagent t1"]);
    let user = json!({ "type": "user", "uuid": "u1", "message": { "content": "Hi" } });
    assert_eq!(short(&conversation.message(&user)), ["a: user Hi"]);
    assert_eq!(conversation.message(&user), []);
    let mut replayed = user.clone();
    replayed["uuid"] = "u2".into();
    replayed["isReplay"] = true.into();
    assert_eq!(conversation.message(&replayed), []);
}

#[test]
fn shortening_shows_one_mark_however_long_it_takes() {
    let mut conversation = running();
    let status = json!({ "type": "system", "subtype": "status", "status": "compacting" });
    assert_eq!(short(&conversation.message(&status)), ["a: compaction"]);
    assert_eq!(conversation.message(&status), []);
    let done = json!({ "type": "system", "subtype": "compact_boundary",
                       "compact_metadata": { "trigger": "manual", "pre_tokens": 9 } });
    let events = conversation.message(&done);
    let What::Item(Item::Other(row)) = &events[0].what else {
        panic!("not a mark");
    };
    let expected = json!({ "type": "compaction", "status": "completed", "trigger": "manual",
                           "preTokens": 9 });
    assert_eq!(Value::Object(row.clone()), expected);
}
