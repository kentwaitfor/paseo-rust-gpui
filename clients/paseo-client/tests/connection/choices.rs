//! What the user chooses for an agent. The cases come from Paseo's tests of its queue for them.

use std::sync::{Arc, Mutex};

use paseo_client::directory::{Choice, Notice, Tone};
use paseo_client::questions::Failure;
use serde_json::{Value, json};

use crate::support::Rig;

type Results = Arc<Mutex<Vec<(usize, Result<Option<Notice>, Failure>)>>>;

struct Story {
    rig: Rig,
    results: Results,
    chosen: usize,
}

fn agent(more: &Value) -> Value {
    let mut said = json!({
        "id": "a", "provider": "mock", "cwd": "/", "workspaceId": "w", "model": "old",
        "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z",
        "lastUserMessageAt": null, "status": "idle",
        "capabilities": {
            "supportsStreaming": true, "supportsSessionPersistence": true,
            "supportsDynamicModes": true, "supportsMcpServers": true,
            "supportsReasoningStream": true, "supportsToolInvocations": true,
        },
        "currentModeId": "plan", "availableModes": [], "pendingPermissions": [],
        "persistence": null, "title": null, "labels": {}, "options": { "fast_mode": false },
    });
    let more = more.as_object().unwrap().clone();
    said.as_object_mut().unwrap().extend(more);
    said
}

fn mode(id: &str) -> Choice {
    Choice::Mode(id.into())
}

fn thinking(id: &str) -> Choice {
    Choice::Thinking(id.into())
}

impl Story {
    fn new() -> Self {
        let mut story = Self {
            rig: Rig::connected(),
            results: Results::default(),
            chosen: 0,
        };
        story.say(&json!({}));
        story
    }

    /// The daemon tells how the agent is.
    fn say(&mut self, more: &Value) {
        let said = serde_json::from_value(agent(more)).unwrap();
        self.rig
            .does_with_directory(|directory, _, _| directory.accept_agent(said));
        self.rig.directory.take_changed();
    }

    /// Chooses something. The first is number 0.
    fn choose(&mut self, choice: Choice) {
        let (number, results) = (self.chosen, self.results.clone());
        self.chosen += 1;
        self.rig.does_with_directory(|directory, connection, now| {
            let done = move |result| results.lock().unwrap().push((number, result));
            directory.choose(now, connection, "a", choice, Box::new(done));
        });
        self.rig.directory.take_changed();
    }

    /// What the daemon was asked for so far.
    fn asked(&self) -> Vec<String> {
        let asked = self.rig.sent.iter().map(|(_, sent)| &sent["message"]);
        let what = |asked: &Value| {
            let keys = ["modeId", "modelId", "thinkingOptionId"];
            let chosen = keys.iter().find_map(|key| asked[*key].as_str());
            chosen.map_or_else(|| asked["config"]["options"].to_string(), Into::into)
        };
        asked.map(what).collect()
    }

    /// The daemon answers the last question.
    fn answer(&mut self, more: &Value) {
        let asked = self.rig.asked(0);
        let name = asked["type"]
            .as_str()
            .unwrap()
            .replace("request", "response");
        let mut payload = json!({
            "requestId": asked["requestId"], "agentId": "a", "accepted": true, "error": null,
        });
        let more = more.as_object().unwrap().clone();
        payload.as_object_mut().unwrap().extend(more);
        self.rig
            .say(0, &json!({ "type": name, "payload": payload }));
        self.rig.directory.take_changed();
    }

    /// The model, the mode, the level and the fast mode, as the user sees them.
    fn shown(&self) -> [String; 4] {
        let shown = self.rig.directory.shown();
        let agent = shown.wanted.of(&shown.agents.get("a").unwrap().said);
        let fast = agent.options.as_ref().and_then(|all| all.get("fast_mode"));
        let text = |id: Option<&String>| id.cloned().unwrap_or_default();
        [
            text(agent.model.as_ref()),
            text(agent.current_mode_id.as_ref()),
            text(agent.thinking_option_id.as_ref().and_then(Option::as_ref)),
            fast.map(ToString::to_string).unwrap_or_default(),
        ]
    }

    fn results(&self) -> Vec<(usize, Result<Option<Notice>, String>)> {
        let results = self.results.lock().unwrap();
        let text = |(number, result): &(usize, Result<_, Failure>)| {
            let result = result.clone().map_err(|failure| failure.to_string());
            (*number, result)
        };
        results.iter().map(text).collect()
    }
}

#[test]
fn a_choice_shows_at_once_and_until_the_agent_says_so() {
    let mut story = Story::new();
    story.choose(mode("build"));
    assert_eq!(story.shown(), ["old", "build", "", "false"]);
    assert_eq!(story.asked(), ["build"]);
    story.say(&json!({ "title": "Something else" }));
    assert_eq!(story.shown()[1], "build");
    story.answer(&json!({}));
    assert_eq!(story.shown()[1], "build");
    assert_eq!(story.results(), [(0, Ok(None))]);
    story.say(&json!({ "currentModeId": "build" }));
    assert!(story.rig.directory.wake_at().is_none());
    // From now on, the agent has the last word.
    story.say(&json!({ "currentModeId": "ask" }));
    assert_eq!(story.shown()[1], "ask");
}

#[test]
fn it_does_not_wait_longer_than_a_second_for_the_agent() {
    let mut story = Story::new();
    story.choose(mode("build"));
    story.answer(&json!({}));
    story.rig.advance(999);
    assert_eq!(story.shown()[1], "build");
    story.rig.advance(1);
    assert_eq!(story.shown()[1], "plan");
}

#[test]
fn only_the_last_of_quick_choices_is_asked_for() {
    let mut story = Story::new();
    for id in ["one", "two", "three"] {
        story.choose(thinking(id));
    }
    story.choose(mode("build"));
    assert_eq!(story.asked(), ["one"]);
    assert_eq!(story.shown(), ["old", "build", "three", "false"]);
    assert_eq!(story.results(), [(1, Ok(None))]);
    // Nobody cares any more that the first one failed.
    story.answer(&json!({ "accepted": false, "error": "no" }));
    assert_eq!(story.asked(), ["one", "three"]);
    assert_eq!(story.shown()[2], "three");
    assert_eq!(story.results()[1], (0, Ok(None)));
    story.answer(&json!({}));
    assert_eq!(story.asked(), ["one", "three", "build"]);
}

#[test]
fn nothing_overtakes_another_model() {
    let mut story = Story::new();
    story.choose(mode("build"));
    story.choose(thinking("low"));
    story.choose(Choice::Model("new".into()));
    story.choose(thinking("high"));
    story.choose(Choice::Model("newer".into()));
    for _ in 0..4 {
        story.answer(&json!({}));
    }
    assert_eq!(story.asked(), ["build", "low", "new", "high", "newer"]);
}

#[test]
fn what_the_daemon_refuses_is_taken_back() {
    let mut story = Story::new();
    story.choose(Choice::Model("new".into()));
    story.choose(Choice::Option("fast_mode".into(), true.into()));
    assert_eq!(story.shown(), ["new", "plan", "", "true"]);
    story.answer(&json!({ "accepted": false, "error": "Not for you" }));
    assert_eq!(story.shown(), ["old", "plan", "", "true"]);
    assert_eq!(story.asked(), ["new", r#"{"fast_mode":true}"#]);
    story.answer(&json!({ "accepted": false }));
    assert_eq!(story.shown()[3], "false");
    let errors = story
        .results()
        .into_iter()
        .map(|(_, result)| result.unwrap_err());
    let expected = ["Not for you", "applyAgentConfig rejected"];
    assert!(errors.eq(expected));
}

#[test]
fn an_option_can_be_taken_back() {
    let mut story = Story::new();
    story.choose(Choice::Option("fast_mode".into(), Value::Null));
    assert_eq!(story.shown()[3], "");
    story.answer(&json!({}));
    story.say(&json!({ "options": {} }));
    assert!(story.rig.directory.wake_at().is_none());
}

#[test]
fn another_name_for_the_model_counts_as_the_agents_word() {
    let mut story = Story::new();
    story.choose(Choice::Model("new".into()));
    story.answer(&json!({}));
    assert_eq!(story.shown()[0], "new");
    story.say(&json!({ "model": "new-2026" }));
    assert_eq!(story.shown()[0], "new-2026");
}

#[test]
fn the_provider_can_have_something_to_say() {
    let mut story = Story::new();
    story.choose(mode("build"));
    story.answer(&json!({ "notice": { "type": "warning", "message": "From the next turn on" } }));
    let notice = Notice {
        tone: Tone::Warning,
        text: "From the next turn on".into(),
    };
    assert_eq!(story.results(), [(0, Ok(Some(notice)))]);
}

#[test]
fn another_provider_ends_it() {
    let mut story = Story::new();
    story.choose(mode("build"));
    story.choose(thinking("high"));
    story.say(&json!({ "provider": "other" }));
    assert_eq!(story.shown()[1..3], ["plan", ""]);
    assert_eq!(story.results(), [(1, Ok(None)), (0, Ok(None))]);
    assert_eq!(story.asked(), ["build"]);
    // The answer is for nobody.
    story.answer(&json!({}));
    assert_eq!(story.asked(), ["build"]);
}

#[test]
fn several_choices_go_together_and_end_by_themselves() {
    let mut story = Story::new();
    let several = vec![
        Choice::Model("new".into()),
        mode("build"),
        thinking("high"),
        Choice::Option("fast_mode".into(), true.into()),
    ];
    story.choose(mode("ask"));
    story.choose(Choice::Several(several));
    assert_eq!(story.shown(), ["new", "build", "high", "true"]);
    story.choose(mode("plan"));
    story.answer(&json!({}));
    let asked = story.rig.asked(0);
    assert_eq!(asked["type"], "agent.config.apply.request");
    let config = json!({
        "modelId": "new", "modeId": "build", "thinkingOptionId": "high",
        "options": { "fast_mode": true },
    });
    assert_eq!(asked["config"], config);
    assert_eq!(story.shown(), ["new", "plan", "high", "true"]);

    // What the agent does not take goes back, but not what was chosen since.
    story.answer(&json!({ "accepted": false, "error": "no" }));
    assert_eq!(story.shown(), ["old", "plan", "", "false"]);
    let results = story.results();
    assert_eq!(results[0], (0, Ok(None)));
    assert!(
        matches!(&results[1], (1, Err(why)) if why.contains("no")),
        "{results:?}"
    );
}
