use super::*;

/// A conversation and the time in it.
struct Told {
    conversation: Conversation,
    now: Instant,
}

impl Told {
    /// The first turn has just begun.
    fn new() -> Self {
        let mut conversation = Conversation::new(vec![]);
        conversation.opened(&json!({ "sessionId": "s" }), true);
        conversation.begin("1", 1, &"Hi".into());
        let now = Instant::now();
        Self { conversation, now }
    }

    fn update(&mut self, update: Value) {
        let params = json!({ "sessionId": "s", "update": update });
        self.conversation.update(&params, self.now);
    }

    fn says(&mut self, text: &str) {
        let content = json!({ "type": "text", "text": text });
        self.update(json!({ "sessionUpdate": "agent_message_chunk", "content": content }));
    }

    fn used(&mut self) {
        self.update(json!({ "sessionUpdate": "usage_update", "used": 1, "size": 9 }));
    }

    fn runs(&mut self, id: &str, input: Value) {
        self.update(json!({
            "sessionUpdate": "tool_call", "toolCallId": id, "name": "run_command",
            "status": "in_progress", "rawInput": input,
        }));
    }

    fn ran(&mut self, id: &str) {
        self.update(json!({
            "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
        }));
    }

    fn asks(&mut self, tool: &str) {
        let params = json!({
            "toolCall": { "toolCallId": tool, "title": "T", "name": "run_command" },
            "options": [
                { "optionId": "y", "name": "Yes", "kind": "allow_once" },
                { "optionId": "n", "name": "No", "kind": "reject_once" },
            ],
        });
        self.conversation.ask(json!("r"), &params, self.now);
    }

    fn answers(&mut self, number: u64, why: &str) {
        let answer = json!({ "stopReason": why });
        self.conversation
            .finished(number, Ok(answer), None, self.now);
    }

    fn refuses(&mut self, number: u64) {
        let refused = Refusal::Refused {
            code: -1,
            message: "Broken".into(),
        };
        let details = Some("Broken | code=-1".into());
        self.conversation
            .finished(number, Err(refused), details, self.now);
    }

    fn later(&mut self, time: Duration) {
        self.now += time;
        self.conversation.settle(self.now);
    }

    /// What happened since the last time, in short.
    fn news(&mut self) -> Vec<String> {
        let name = |event: Event| {
            let what = match event.what {
                What::Item(Item::AssistantMessage { text, .. }) => format!("says {text}"),
                What::Item(Item::ToolCall(call)) => format!("{} {:?}", call.call_id, call.status),
                What::Item(Item::Other(row)) if row["type"] == "notification" => {
                    format!("{} {}", row["level"], row["message"])
                }
                What::Item(item) => item.kind().into(),
                What::Used(_) => return None,
                What::Asked(_) => "asked".into(),
                What::Answered { .. } => "answered".into(),
                What::Ended(Outcome::Completed { .. }) => "completed".into(),
                What::Ended(Outcome::Failed { error, .. }) => format!("failed {error}"),
                What::Ended(Outcome::Canceled { .. }) => "canceled".into(),
                What::Mode(mode) => format!("mode {mode}"),
                What::Model { id, .. } => format!("model {id}"),
                What::Thinking(level) => format!("thinking {level:?}"),
                What::Options(options) => format!("options {}", Value::from(options)),
                other => panic!("unexpected: {other:?}"),
            };
            Some(format!("{}: {what}", event.turn))
        };
        let events = self.conversation.take().events.into_iter();
        events.filter_map(name).collect()
    }
}

/// A turn whose first message is answered while a command still runs.
fn background() -> Told {
    let mut told = Told::new();
    told.runs("a", json!({ "CommandLine": "x" }));
    told.says("Started");
    told.used();
    told.answers(1, "end_turn");
    assert_eq!(told.news(), ["1: a Running", "1: says Started"]);
    told
}

#[test]
fn a_used_up_quota_fails_the_turn() {
    for words in [
        "Some answer\n⚠ agent executor error: no quota\n",
        "⚠\u{fe0f} agent executor error: no quota",
        "agent executor error: no quota\n",
    ] {
        let mut told = Told::new();
        told.says(words);
        told.answers(1, "end_turn");
        assert_eq!(
            told.news()[1..],
            ["1: failed agent executor error: no quota"]
        );
    }
    for words in [
        "They said: agent executor error: x",
        "agent executor error: x\nand more",
        "agent executor error: ",
    ] {
        let mut told = Told::new();
        told.says(words);
        told.answers(1, "end_turn");
        assert_eq!(told.news()[1..], ["1: completed"], "{words}");
    }
}

#[test]
fn only_the_last_words_can_fail_a_turn() {
    let mut told = Told::new();
    told.says("agent executor error: x");
    told.runs("a", Value::Null);
    told.ran("a");
    told.answers(1, "end_turn");
    assert_eq!(told.news().last().unwrap(), "1: completed");
}

#[test]
fn a_turn_goes_on_while_a_command_runs() {
    let mut told = background();
    told.later(QUIET * 2);
    assert_eq!(told.news(), [""; 0]);
    told.ran("a");
    told.says("It is over");
    told.used();
    told.later(SETTLED / 2);
    assert_eq!(told.news(), ["1: a Completed", "1: says It is over"]);
    told.later(SETTLED);
    assert_eq!(told.news(), ["1: completed"]);
    assert_eq!(told.conversation.turn(), None);
}

#[test]
fn a_silent_agent_gets_more_time() {
    let mut told = background();
    told.ran("a");
    told.news();
    told.later(SETTLED * 2);
    assert_eq!(told.news(), [""; 0]);
    told.later(QUIET);
    assert_eq!(told.news(), ["1: completed"]);
}

#[test]
fn a_late_failure_fails_the_turn() {
    let mut told = background();
    told.ran("a");
    told.says("agent executor error: x");
    told.used();
    told.news();
    told.later(SETTLED);
    assert_eq!(told.news(), ["1: failed agent executor error: x"]);
}

#[test]
fn a_program_that_serves_something_does_not_keep_the_turn_open() {
    let mut told = Told::new();
    told.runs("a", json!({ "IsDaemon": true }));
    told.answers(1, "end_turn");
    let want = ["1: a Running", "1: a Completed", "1: completed"];
    assert_eq!(told.news(), want);
}

#[test]
fn a_turn_waits_for_the_user_and_for_the_summary() {
    let mut told = background();
    told.asks("b");
    told.ran("a");
    told.says("Well");
    told.used();
    told.later(QUIET);
    told.update(json!({ "sessionUpdate": "compaction_update", "compactionId": "c" }));
    let yes = Answer::Allow {
        selected_action_id: None,
        updated_input: None,
        updated_permissions: None,
    };
    let answered = told.conversation.answer("permission:b", &yes, told.now);
    assert_eq!(answered, Ok(()));
    told.later(QUIET);
    let done = json!({
        "sessionUpdate": "compaction_update", "compactionId": "c", "status": "completed",
    });
    told.update(done);
    told.later(QUIET);
    let news = told.news();
    assert_eq!(news.iter().filter(|one| *one == "1: compaction").count(), 2);
    assert_eq!(news.last().unwrap(), "1: completed");
}

#[test]
fn more_messages_go_to_the_agent_one_after_another() {
    let mut told = background();
    assert!(told.conversation.takes_more("1"));
    told.conversation.add(2, json!("b"), told.now);
    told.conversation.add(3, json!("c"), told.now);
    assert_eq!(told.conversation.take().next, Some((2, json!("b"))));
    // The turn goes on without the message that the agent refused.
    told.refuses(2);
    let happened = told.conversation.take();
    assert_eq!(happened.next, Some((3, json!("c"))));
    told.conversation.happened.events = happened.events;
    told.ran("a");
    told.later(QUIET * 2);
    let refused = r#"1: "error" "Follow-up prompt failed\nBroken""#;
    assert_eq!(told.news(), [refused, "1: a Completed"]);
    told.says("All");
    told.used();
    told.answers(3, "end_turn");
    told.later(QUIET);
    assert_eq!(told.news(), ["1: says All", "1: completed"]);
}

#[test]
fn a_message_that_failed_does_not_end_a_turn_that_has_more() {
    let mut told = background();
    told.conversation.add(2, json!("b"), told.now);
    told.conversation.add(3, json!("c"), told.now);
    told.says("agent executor error: full");
    told.news();
    told.answers(2, "end_turn");
    let failed = r#"1: "error" "Follow-up prompt failed\nagent executor error: full""#;
    assert_eq!(told.news(), [failed]);
    assert_eq!(told.conversation.turn(), Some("1"));
}

#[test]
fn a_new_turn_leaves_the_commands_of_the_last_one_running() {
    let mut told = background();
    told.conversation.begin("2", 2, &"Hi".into());
    assert_eq!(told.news(), ["1: completed"]);
    told.answers(2, "end_turn");
    told.ran("a");
    told.says("Both");
    told.used();
    told.later(SETTLED);
    assert_eq!(
        told.news(),
        ["2: a Completed", "2: says Both", "2: completed"]
    );
}

#[test]
fn a_turn_takes_what_it_left_open_with_it() {
    type End = fn(&mut Told);
    let ends: [(End, &str, &str); 3] = [
        (
            |told| told.answers(1, "max_tokens"),
            "Completed",
            "completed",
        ),
        (|told| told.answers(1, "cancelled"), "Canceled", "canceled"),
        (|told| told.refuses(1), "Failed", "failed Broken"),
    ];
    for (end, tool, turn) in ends {
        let mut told = Told::new();
        told.runs("a", Value::Null);
        told.asks("a");
        end(&mut told);
        let want = [
            "1: a Running".to_owned(),
            "1: asked".into(),
            format!("1: a {tool}"),
            "1: answered".into(),
            format!("1: {turn}"),
        ];
        assert_eq!(told.news(), want);
    }
}

#[test]
fn a_stopped_turn_ignores_what_its_commands_still_say() {
    let mut told = background();
    assert!(told.conversation.stop());
    assert!(!told.conversation.takes_more("1"));
    told.conversation.stopped("1");
    told.ran("a");
    assert_eq!(told.news(), ["1: a Canceled", "1: canceled"]);

    // While the agent still answers, it says itself when it has stopped.
    let mut told = Told::new();
    told.runs("a", Value::Null);
    assert!(!told.conversation.stop());
    told.asks("b");
    let refused = json!({ "outcome": { "outcome": "cancelled" } });
    let answers = std::mem::take(&mut told.conversation.happened.answers);
    assert_eq!(answers, [(json!("r"), refused)]);
    // Even if it says that all is well, its commands do not go on.
    told.answers(1, "end_turn");
    assert_eq!(told.news().last().unwrap(), "1: completed");
}

#[test]
fn a_program_that_ends_fails_the_turn() {
    let mut told = Told::new();
    told.asks("a");
    told.conversation.lost("gone");
    let want = ["1: asked", "1: answered", "1: failed gone"];
    assert_eq!(told.news(), want);
    told.conversation.lost("gone");
    assert_eq!(told.news(), [""; 0]);
}

#[test]
fn an_answer_has_to_fit_the_request() {
    let mut told = Told::new();
    told.asks("a");
    let mut answer = |action: Option<&str>| {
        let no = Answer::Deny {
            selected_action_id: action.map(Into::into),
            message: None,
            interrupt: None,
        };
        let answered = told.conversation.answer("permission:a", &no, told.now);
        answered.map_err(|error| error.0)
    };
    let want = "ACP permission action 'y' does not exist or does not match 'deny' behavior";
    assert_eq!(answer(Some("y")), Err(want.into()));
    assert_eq!(answer(None), Ok(()));
    let missing = "No pending permission request with id 'permission:a'";
    assert_eq!(answer(None), Err(missing.into()));
    let chosen = json!({ "outcome": { "outcome": "selected", "optionId": "n" } });
    let answers = told.conversation.take().answers;
    assert_eq!(answers, [(json!("r"), chosen)]);
}

#[test]
fn an_earlier_conversation_is_only_repeated_to_who_reads_it() {
    let load = |read: bool| {
        let mut told = Told::new();
        told.conversation = Conversation::default();
        told.conversation.resume("s", read);
        let user = json!({ "type": "text", "text": "Hi" });
        told.update(json!({ "sessionUpdate": "user_message_chunk", "content": user }));
        told.says("a");
        told.says("b");
        told.runs("t", Value::Null);
        told.ran("t");
        told.conversation.opened(&Value::Null, true);
        assert_eq!(told.news(), [""; 0]);
        told
    };
    let items = load(true).conversation.read();
    let kinds: Vec<_> = items.iter().map(Item::kind).collect();
    assert_eq!(kinds, ["user_message", "assistant_message", "tool_call"]);
    assert_eq!(items[1].streamed_text(), Some("ab"));
    let mut told = load(false);
    told.conversation.begin("1", 1, &"Hi".into());
    told.says("new");
    assert_eq!(told.news(), ["1: says new"]);
}

#[test]
fn the_user_sees_what_the_agent_changes_by_itself() {
    let options = |model: &str, level: &str, mode: &str, loud: bool| {
        let select = |id: &str, category: &str, now: &str| {
            json!({
                "id": id, "category": category, "type": "select", "currentValue": now,
                "options": [{ "value": now, "name": now }],
            })
        };
        json!([
            select("model", "model", model),
            select("level", "thought_level", level),
            select("mode", "mode", mode),
            { "id": "loud", "name": "Loud", "type": "boolean", "currentValue": loud },
        ])
    };
    let mut told = Told::new();
    let opened = json!({ "configOptions": options("m", "low", "default", true) });
    told.conversation.opened(&opened, true);
    told.conversation.tell_state();
    let want = ["1: model m", r#"1: options {"loud":true}"#];
    assert_eq!(told.news(), want);
    let options = options("n", "high", "plan", false);
    told.update(json!({ "sessionUpdate": "config_option_update", "configOptions": options }));
    let news = told.conversation.take().events;
    let all: Vec<_> = news.into_iter().map(|event| event.what).collect();
    assert!(matches!(&all[0], What::Modes(_)));
    assert_eq!(all[1], What::Mode("plan".into()));
    assert!(matches!(&all[2], What::Model { id, settings } if id == "n" && settings.len() == 1));
    assert_eq!(all[3], What::Thinking(Some("high".into())));
    let quiet = json!({ "loud": false }).as_object().cloned();
    assert_eq!(all[4], What::Options(quiet.unwrap()));
    assert_eq!(all.len(), 5);
}

#[test]
fn full_access_allows_a_tool_once_or_asks() {
    let answer = |mode: &str, session: &str, options: Value| {
        let mut told = Told::new();
        let modes = json!({
            "currentModeId": mode, "availableModes": [{ "id": mode, "name": mode }],
        });
        told.conversation.opened(&json!({ "modes": modes }), true);
        told.conversation.allow_all(true);
        let params = json!({
            "sessionId": session, "toolCall": { "toolCallId": "a" }, "options": options,
        });
        told.conversation.ask(json!("r"), &params, told.now);
        let answers = told.conversation.take().answers;
        let answer = answers.first();
        answer.map(|(_, answer)| answer["outcome"]["optionId"].clone())
    };
    let one = |id: &str, kind: &str| json!({ "optionId": id, "name": id, "kind": kind });
    let both = json!([one("always", "allow_always"), one("once", "allow_once")]);
    assert_eq!(answer("default", "s", both.clone()), Some(json!("once")));
    assert_eq!(answer("auto", "s", both.clone()), None);
    assert_eq!(answer("default", "other", both), None);
    // Two ways to allow it once differ in something that only the user can decide.
    let unclear = json!([one("a", "allow_once"), one("b", "allow_once")]);
    assert_eq!(answer("default", "s", unclear), None);
    assert_eq!(
        answer("default", "s", json!([one("a", "allow_always")])),
        None
    );
}

#[test]
fn full_access_ends_when_the_agent_changes_the_mode() {
    let mut told = Told::new();
    let modes = json!({
        "currentModeId": "default",
        "availableModes": [{ "id": "default", "name": "D" }, { "id": "plan", "name": "P" }],
    });
    told.conversation.opened(&json!({ "modes": modes }), true);
    told.conversation.allow_all(true);
    let mut mode = |mode: &str| {
        told.update(json!({ "sessionUpdate": "current_mode_update", "currentModeId": mode }));
        told.conversation.state().mode.unwrap()
    };
    assert_eq!(mode("default"), "full-access");
    assert_eq!(mode("plan"), "plan");
    assert_eq!(mode("default"), "default");
}

fn a_form(session: &str) -> Value {
    json!({
        "sessionId": session, "mode": "form", "message": "Which one?", "toolCallId": "a",
        "requestedSchema": {
            "type": "object",
            "properties": { "q": { "type": "string", "title": "Pick", "enum": ["A", "B"] } },
        },
    })
}

#[test]
fn a_form_is_a_question_for_the_user() {
    let mut told = Told::new();
    // Full access is about tools, not about questions.
    told.conversation.allow_all(true);
    told.runs("a", json!({}));
    told.conversation.take();
    told.conversation
        .ask_form(json!("f"), &a_form("s"), told.now);
    let happened = told.conversation.take();
    assert_eq!(happened.answers, []);
    let What::Asked(request) = &happened.events[0].what else {
        panic!("{happened:?}");
    };
    assert_eq!(request.id, "elicitation:a:1");
    assert_eq!(
        (request.kind, &*request.name),
        (RequestKind::Question, "run_command")
    );
    assert_eq!(request.title.as_deref(), Some("Pick"));
    assert_eq!(request.description.as_deref(), Some("Which one?"));
    // The end of the tool does not end the question.
    told.ran("a");
    assert_eq!(told.conversation.take().answers, []);

    let input = json!({ "answers": { "Question": "B" } });
    let answer = Answer::Allow {
        selected_action_id: None,
        updated_input: input.as_object().cloned(),
        updated_permissions: None,
    };
    let answered = told
        .conversation
        .answer("elicitation:a:1", &answer, told.now);
    answered.unwrap();
    let reply = json!({ "action": "accept", "content": { "q": "B" } });
    assert_eq!(told.conversation.take().answers, [(json!("f"), reply)]);
}

#[test]
fn a_form_that_nobody_can_answer_is_refused() {
    let mut told = Told::new();
    let ask = |told: &mut Told, params: &Value| {
        told.conversation.ask_form(json!("f"), params, told.now);
        let mut answers = told.conversation.take().answers;
        answers.pop().map(|(_, answer)| answer)
    };
    let other = json!({ "sessionId": "s", "mode": "url" });
    assert_eq!(ask(&mut told, &a_form("other")), Some(form::declined()));
    assert_eq!(ask(&mut told, &other), Some(form::declined()));
    assert_eq!(ask(&mut told, &a_form("s")), None);
    // It ends with its turn.
    told.answers(1, "end_turn");
    let answers = told.conversation.take().answers;
    assert_eq!(answers, [(json!("f"), form::canceled())]);
    assert_eq!(ask(&mut told, &a_form("s")), Some(form::declined()));
    told.conversation.begin("2", 2, &"Hi".into());
    told.conversation.stop();
    assert_eq!(ask(&mut told, &a_form("s")), Some(form::canceled()));
}
