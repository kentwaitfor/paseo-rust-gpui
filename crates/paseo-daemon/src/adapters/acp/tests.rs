//! Whole conversations with a scripted program. What it does is in Paseo's own tests, too.

use std::collections::BTreeMap;
use std::time::Duration;

use paseo_core::agents::{Answer, Change, Config, Mode, Outcome, Prompt, Session};
use paseo_core::timeline::{Item, ToolStatus};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::*;
use crate::providers::{Event, What};

/// The program. `$1` is a script that says what else it does with a line. `answer` answers the
/// line's request, and `update` tells something about the conversation.
pub const PROGRAM: &str = r#"
id=
session='"sessionId":"s"'
say() { printf '{"jsonrpc":"2.0",%s}\n' "$1"; }
answer() { say "\"id\":$id,\"result\":$1"; }
refuse() { say "\"id\":$id,\"error\":$1"; }
update() { say "\"method\":\"session/update\",\"params\":{$session,\"update\":$1}"; }
text() { update "{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{\"type\":\"text\",\"text\":\"$1\"}}"; }
ask() {
  tool="\"toolCallId\":\"$2\",\"title\":\"echo\",\"kind\":\"execute\",\"status\":\"pending\""
  update "{\"sessionUpdate\":\"tool_call\",$tool}"
  options='[{"optionId":"yes","name":"Yes","kind":"allow_once"},{"optionId":"no","name":"No","kind":"reject_once"}]'
  say "\"id\":\"$1\",\"method\":\"session/request_permission\",\"params\":{$session,\"toolCall\":{$tool},\"options\":$options}"
}
prompts=0
while IFS= read -r line; do
  method=${line#*\"method\":\"}; method=${method%%\"*}
  id=${line#*\"id\":}; id=${id%%,*}
  case $line in *'"result"'* | *'"error"'*) method=reply ;; esac
  case $method in session/prompt) prompts=$((prompts + 1)) ;; esac
  eval "$1"
  case $method in
    initialize) answer '{"protocolVersion":1,"agentCapabilities":{}}' ;;
    session/new) answer '{"sessionId":"s"}' ;;
    session/prompt) text "echo"; answer '{"stopReason":"end_turn"}' ;;
    session/cancel | reply) ;;
    *) answer '{}' ;;
  esac
done
"#;

fn acp(script: &str) -> Acp {
    let command = ["/bin/sh", "-c", PROGRAM, "agent", script];
    let command = command.map(str::to_owned).to_vec();
    Acp {
        label: Some("Own".into()),
        id: "own".into(),
        launch: Launch::new("", Some(command), BTreeMap::new()),
        models: vec![],
    }
}

pub fn opening(config: Config) -> Opening {
    Opening {
        agent: "a".into(),
        cwd: std::env::temp_dir().to_str().unwrap().into(),
        config,
        ..Opening::default()
    }
}

async fn open(script: &str, config: Config) -> Opened {
    acp(script).open(opening(config)).await.unwrap()
}

async fn refused(script: &str, config: Config) -> String {
    let opened = acp(script).open(opening(config)).await;
    opened.err().expect("it opens").0
}

/// What happens next. How the conversation is saved has a test of its own.
async fn next(events: &mut mpsc::Receiver<Event>) -> Event {
    loop {
        let next = tokio::time::timeout(Duration::from_secs(20), events.recv()).await;
        let next = next.expect("nothing happens").expect("the events ended");
        if !matches!(next.what, What::Saved(_)) {
            return next;
        }
    }
}

/// Everything until the turn ends.
pub async fn turn(events: &mut mpsc::Receiver<Event>) -> (Vec<Event>, Outcome) {
    let mut all = vec![];
    loop {
        let event = next(events).await;
        if let What::Ended(outcome) = event.what {
            return (all, outcome);
        }
        all.push(event);
    }
}

pub fn said(events: &[Event]) -> String {
    let text = |event: &Event| match &event.what {
        What::Item(Item::AssistantMessage { text, .. }) => text.clone(),
        _ => String::new(),
    };
    events.iter().map(text).collect()
}

fn requests(events: &[Event]) -> Vec<String> {
    let request = |event: &Event| match &event.what {
        What::Asked(request) => Some(request.id.clone()),
        _ => None,
    };
    events.iter().filter_map(request).collect()
}

fn answered(events: &[Event]) -> Vec<(String, Answer)> {
    let answered = |event: &Event| match &event.what {
        What::Answered { request, answer } => Some((request.clone(), answer.clone())),
        _ => None,
    };
    events.iter().filter_map(answered).collect()
}

fn yes() -> Answer {
    Answer::Allow {
        selected_action_id: None,
        updated_input: None,
        updated_permissions: None,
    }
}

fn completed() -> Outcome {
    Outcome::Completed {
        usage: None,
        metrics: vec![],
    }
}

#[tokio::test]
async fn an_agent_answers_and_keeps_its_conversation() {
    let Opened {
        session,
        mut events,
        handle,
    } = open("", Config::default()).await;
    assert_eq!(session.id, "s");
    handle.prompt("1", &"hello".into()).await.unwrap();
    let What::Saved(saved) = events.recv().await.unwrap().what else {
        panic!("nobody can go back to it");
    };
    assert_eq!((saved.id, saved.metadata), (session.id, session.metadata));
    let (happened, outcome) = turn(&mut events).await;
    assert_eq!((said(&happened).as_str(), outcome), ("echo", completed()));
    handle.prompt("1", &"again".into()).await.unwrap();
    let first = events.recv().await.unwrap().what;
    assert!(matches!(first, What::Item(_)), "{first:?}");
    turn(&mut events).await;
    assert!(happened.iter().all(|event| event.turn == "1"));
    handle.close().await;
    drop(handle);
    assert_eq!(events.recv().await, None);
}

#[tokio::test]
async fn a_program_stays_while_a_turn_asks_or_a_command_runs() {
    let script = r#"
case $method in
  session/prompt)
    say "\"id\":\"t\",\"method\":\"terminal/create\",\"params\":{$session,\"command\":\"sleep\",\"args\":[\"60\"]}"
    ask r c; prompt=$id; method=reply ;;
  reply) case $line in *'"optionId"'*) id=$prompt; answer '{"stopReason":"end_turn"}' ;; esac ;;
esac"#;
    let mut opened = open(script, Config::default()).await;
    let handle = opened.handle;
    assert_eq!(handle.can_stop().await, Ok(true));
    handle.prompt("1", &"go".into()).await.unwrap();
    let request = loop {
        if let What::Asked(request) = next(&mut opened.events).await.what {
            break request.id;
        }
    };
    assert_eq!(handle.can_stop().await, Ok(false));
    handle.answer(&request, &yes()).await.unwrap();
    assert_eq!(turn(&mut opened.events).await.1, completed());
    // The command goes on after the turn.
    assert_eq!(handle.can_stop().await, Ok(false));
}

#[tokio::test]
async fn a_program_that_cannot_start_says_why() {
    let script = "echo 'launcher failed: no key' >&2; exit 1";
    let want = "ACP agent process exited before initialization completed (exit code 1)\n\
                launcher failed: no key";
    assert_eq!(refused(script, Config::default()).await, want);
    let catalog = acp(script).catalog("/").await;
    assert_eq!(catalog, Err(ProviderError(want.into())));
    let nowhere = Acp {
        label: Some("Own".into()),
        id: "own".into(),
        launch: Launch::new("", Some(vec!["/nowhere/x".into()]), BTreeMap::new()),
        models: vec![],
    };
    assert_eq!(nowhere.catalog("/").await, Ok(None));
    let opened = nowhere.open(opening(Config::default())).await;
    assert_eq!(opened.err().unwrap().0, "Provider 'own' is not available");
}

const OFFER: &str = r#"
case $method in session/new) answer '{"sessionId":"s",
"modes":{"currentModeId":"agent","availableModes":[{"id":"agent","name":"Agent"},{"id":"plan","name":"Plan"}]},
"models":{"currentModelId":"m","availableModels":[{"modelId":"m","name":"M"},{"modelId":"n","name":"N"}]},
"configOptions":[{"id":"effort","name":"Effort","category":"thought_level","type":"select","currentValue":"low",
"options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]}' | tr -d '\n'; echo; method=done ;; esac
case $method in done) continue ;; esac
"#;

fn offer(more: &str) -> String {
    format!("{OFFER}{more}")
}

#[tokio::test]
async fn the_users_choices_reach_the_agent() {
    let log = std::env::temp_dir().join(format!("acp-{}", uuid::Uuid::new_v4()));
    let script = offer(&format!(
        "case $method in session/set*) echo \"$line\" >> '{}' ;; esac",
        log.display()
    ));
    let config = Config {
        mode: Some("plan".into()),
        model: Some("n".into()),
        thinking: Some("low".into()),
        ..Config::default()
    };
    let Opened {
        session, handle, ..
    } = open(&script, config).await;
    let now = (session.mode, session.model, session.thinking);
    let want = ("plan", "n", "low");
    let want = (want.0.to_owned(), want.1.to_owned(), want.2.to_owned());
    assert_eq!(now, (Some(want.0), Some(want.1), Some(want.2)));
    assert_eq!(session.modes.len(), 2);

    let high = Change::Thinking(Some("high".into()));
    let changed = handle.change(&high).await.unwrap();
    assert_eq!(changed.besides, []);
    // The agent has no such mode, so it stays as it is.
    let other = handle.change(&Change::Mode("other".into())).await.unwrap();
    assert_eq!(other.besides, [Change::Mode("plan".into())]);
    let fixed = json!({ "supportsMcpServers": false });
    let fixed = Change::Options(fixed.as_object().unwrap().clone());
    let error = handle.change(&fixed).await.unwrap_err();
    assert!(
        error.0.contains("cannot change on a running session"),
        "{error}"
    );
    handle.close().await;

    let sent = std::fs::read_to_string(&log).unwrap();
    std::fs::remove_file(&log).unwrap();
    let sent = sent.lines().map(|line| {
        let mut line: Value = serde_json::from_str(line).unwrap();
        (line["method"].take(), line["params"].take())
    });
    let want = [
        (
            "session/set_mode",
            json!({ "sessionId": "s", "modeId": "plan" }),
        ),
        (
            "session/set_model",
            json!({ "sessionId": "s", "modelId": "n" }),
        ),
        (
            "session/set_config_option",
            json!({ "sessionId": "s", "configId": "effort", "value": "high" }),
        ),
    ];
    assert_eq!(
        sent.collect::<Vec<_>>(),
        want.map(|(method, params)| (method.into(), params))
    );
}

#[tokio::test]
async fn an_agent_can_refuse_the_users_choices() {
    let refuse = |method: &str, error: &str| {
        offer(&format!(
            "case $method in {method}) refuse '{error}'; continue ;; esac"
        ))
    };
    let mode = refuse(
        "session/set_mode",
        r#"{"code":-32603,"message":"Internal error","data":{"details":"Mode plan is not allowed"}}"#,
    );
    let plan = Config {
        mode: Some("plan".into()),
        ..Config::default()
    };
    let error = refused(&mode, plan).await;
    assert_eq!(error, "Internal error: Mode plan is not allowed");
    let level = refuse(
        "session/set_config_option",
        r#"{"code":-32602,"message":"Invalid params","data":"This model cannot do that"}"#,
    );
    let high = Config {
        thinking: Some("high".into()),
        ..Config::default()
    };
    let error = refused(&level, high).await;
    assert_eq!(error, "Invalid params: This model cannot do that");
}

#[tokio::test]
async fn an_agent_without_choices_says_so() {
    let plan = Config {
        mode: Some("plan".into()),
        ..Config::default()
    };
    let error = refused("", plan.clone()).await;
    let want = "Invalid mode 'plan' for provider 'own'. Available modes: (none)";
    assert_eq!(error, want);
    let error = refused(&offer("").replace("plan", "code"), plan).await;
    assert!(error.ends_with("Available modes: agent, code"), "{error}");
    let opened = open("", Config::default()).await;
    let change = Change::Mode("other".into());
    let error = opened.handle.change(&change).await.unwrap_err();
    assert_eq!(error.0, "acp does not expose ACP mode switching");
    // A model is only a wish.
    let model = Config {
        model: Some("m".into()),
        ..Config::default()
    };
    let opened = open("", model).await;
    assert_eq!(opened.session.model, None);
    let change = Change::Model(Some("m".into()));
    let error = opened.handle.change(&change).await.unwrap_err();
    assert_eq!(error.0, "acp does not expose ACP model selection");
    let change = Change::Thinking(Some("high".into()));
    let error = opened.handle.change(&change).await.unwrap_err();
    assert_eq!(error.0, "acp does not expose ACP thought-level selection");
}

#[tokio::test]
async fn the_catalog_is_what_a_new_conversation_offers() {
    let catalog = acp(&offer("")).catalog("/").await.unwrap().unwrap();
    let models: Vec<_> = catalog.models.iter().map(|m| (&*m.id, m.default)).collect();
    assert_eq!(models, [("m", Some(true)), ("n", Some(false))]);
    let modes: Vec<_> = catalog.modes.iter().map(|mode| &*mode.id).collect();
    assert_eq!(modes, ["agent", "plan"]);
}

/// Keeps the answer to a request, and tells it in the second turn.
const ASKING: &str = r#"
case $method in reply) got=$(printf %s "$line" | tr -d '"'); continue ;; esac
case $method$prompts in session/prompt2) text "$got"; answer '{"stopReason":"end_turn"}'; continue ;; esac
"#;

#[tokio::test]
async fn a_request_that_a_turn_leaves_open_is_canceled() {
    let ends = [
        ("refuse '{\"code\":-32603,\"message\":\"no\"}'", "failed"),
        ("answer '{\"stopReason\":\"cancelled\"}'", "canceled"),
        ("answer '{\"stopReason\":\"end_turn\"}'", "completed"),
    ];
    for (end, want) in ends {
        let script =
            format!("{ASKING}case $method in session/prompt) ask perm t1; {end}; continue ;; esac");
        let Opened {
            mut events, handle, ..
        } = open(&script, Config::default()).await;
        handle.prompt("1", &"x".into()).await.unwrap();
        let (happened, outcome) = turn(&mut events).await;
        let outcome = match outcome {
            Outcome::Failed {
                error,
                code,
                details,
            } => {
                assert_eq!((&*error, code.as_deref()), ("no", Some("-32603")));
                assert_eq!(details.as_deref(), Some("no | code=-32603"));
                "failed"
            }
            Outcome::Canceled { reason } => {
                assert_eq!(reason, "Interrupted");
                "canceled"
            }
            Outcome::Completed { .. } => "completed",
        };
        assert_eq!(outcome, want);
        let asked = requests(&happened);
        assert_eq!(asked.len(), 1);
        let canceled = Answer::too_late("Permission request canceled");
        assert_eq!(answered(&happened), [(asked[0].clone(), canceled)]);
        handle.prompt("2", &"x".into()).await.unwrap();
        let (happened, _) = turn(&mut events).await;
        let got = "{jsonrpc:2.0,id:perm,result:{outcome:{outcome:cancelled}}}";
        assert_eq!(said(&happened), got, "{want}");
    }
}

#[tokio::test]
async fn a_tool_that_ends_takes_only_its_own_request_back() {
    let script = r#"case $method in session/prompt) ask one t1; ask two t2
        update '{"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"failed"}'
        text over; continue ;; esac"#;
    let Opened {
        mut events, handle, ..
    } = open(script, Config::default()).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    let mut happened = vec![];
    while said(&happened) != "over" {
        happened.push(next(&mut events).await);
    }
    let asked = requests(&happened);
    let answered = answered(&happened);
    assert_eq!((asked.len(), answered.len()), (2, 1));
    assert_eq!(answered[0].0, asked[0]);
    handle.answer(&asked[1], &yes()).await.unwrap();
    let error = handle.answer(&asked[0], &yes()).await.unwrap_err();
    let want = format!("No pending permission request with id '{}'", asked[0]);
    assert_eq!(error.0, want);
}

#[tokio::test]
async fn a_request_between_turns_waits_for_the_user() {
    let script = format!("{ASKING}case $method in session/new) ask perm t1 ;; esac");
    let Opened {
        mut events, handle, ..
    } = open(&script, Config::default()).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    let (happened, _) = turn(&mut events).await;
    let asked = requests(&happened);
    assert_eq!((asked.len(), answered(&happened).len()), (1, 0));
    handle.answer(&asked[0], &yes()).await.unwrap();
    assert_eq!(answered(&[next(&mut events).await])[0].0, asked[0]);
    handle.prompt("2", &"x".into()).await.unwrap();
    let (happened, _) = turn(&mut events).await;
    let got = "{jsonrpc:2.0,id:perm,result:{outcome:{outcome:selected,optionId:yes}}}";
    assert_eq!(said(&happened), got);
}

#[tokio::test]
async fn the_user_can_let_the_daemon_say_yes() {
    let script = format!(
        "{ASKING}case $method in session/prompt) ask perm t1; answer '{{}}'; continue ;; esac"
    );
    let accept = json!({ "auto_accept": true });
    let config = Config {
        provider_options: accept.as_object().cloned(),
        ..Config::default()
    };
    let Opened {
        mut events, handle, ..
    } = open(&script, config).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    assert_eq!(requests(&turn(&mut events).await.0).len(), 0);
    let off = json!({ "auto_accept": false });
    let off = Change::Options(off.as_object().unwrap().clone());
    handle.change(&off).await.unwrap();
    handle.prompt("2", &"x".into()).await.unwrap();
    let (happened, _) = turn(&mut events).await;
    let got = "{jsonrpc:2.0,id:perm,result:{outcome:{outcome:selected,optionId:yes}}}";
    assert_eq!(said(&happened), got);
}

#[tokio::test]
async fn a_turn_can_be_stopped() {
    let script = r#"case $method in
        session/prompt) turn=$id; update '{"sessionUpdate":"tool_call","toolCallId":"t","title":"T"}'; continue ;;
        session/cancel) id=$turn; answer '{"stopReason":"cancelled"}'; continue ;; esac"#;
    let Opened {
        mut events, handle, ..
    } = open(script, Config::default()).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    next(&mut events).await;
    handle.interrupt("1").await.unwrap();
    let (happened, outcome) = turn(&mut events).await;
    let What::Item(Item::ToolCall(tool)) = &happened[0].what else {
        panic!("{happened:?}")
    };
    assert_eq!(tool.status, ToolStatus::Canceled);
    let reason = "Interrupted".into();
    assert_eq!(outcome, Outcome::Canceled { reason });
    // It is over already.
    handle.interrupt("1").await.unwrap();
}

#[tokio::test]
async fn an_agent_that_does_not_stop_is_ended() {
    let script = "case $method in session/prompt) continue ;; esac";
    let Opened {
        mut events, handle, ..
    } = open(script, Config::default()).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    tokio::time::pause();
    handle.interrupt("1").await.unwrap();
    tokio::time::resume();
    let (_, outcome) = turn(&mut events).await;
    let reason = "Interrupted after cancel timeout".into();
    assert_eq!(outcome, Outcome::Canceled { reason });
    let last = next(&mut events).await;
    let What::Ended(Outcome::Failed { error, .. }) = last.what else {
        panic!("{last:?}")
    };
    assert!(error.starts_with("Stopped unresponsive acp process after cancel timed out."));
    let refused = handle.prompt("2", &"x".into()).await;
    assert_eq!(refused, Err(ProviderError(error)));
}

#[tokio::test]
async fn a_turn_fails_when_the_program_ends_in_it() {
    let script = "case $method in session/prompt) echo 'last words' >&2; exit 7 ;; esac";
    let Opened {
        mut events, handle, ..
    } = open(script, Config::default()).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    let (_, outcome) = turn(&mut events).await;
    let error = "ACP agent exited unexpectedly (7)".into();
    assert_eq!(
        outcome,
        Outcome::Failed {
            error,
            code: None,
            details: Some("last words".into())
        }
    );
    // This one cannot go on with an earlier conversation, so it stays as it is.
    let refused = handle.prompt("2", &"x".into()).await;
    let want = "ACP agent disconnected (exit code 7)";
    assert_eq!(refused, Err(ProviderError(want.into())));
    drop(handle);
    assert_eq!(events.recv().await, None);
}

const LOADING: &str = r#"case $method in
    initialize) answer '{"agentCapabilities":{"loadSession":true}}'; continue ;;
    session/load) text "old"; answer '{}'; text "new"; continue ;; esac
"#;

#[tokio::test]
async fn an_agent_goes_on_with_an_earlier_conversation() {
    let earlier = || Opening {
        resume: Some(Session {
            id: "s".into(),
            ..Session::default()
        }),
        ..opening(Config::default())
    };
    let opened = acp(LOADING).open(earlier()).await.unwrap();
    let mut events = opened.events;
    assert_eq!(opened.session.id, "s");
    // What it repeats is no news, but a reload asks for it.
    assert_eq!(said(&[next(&mut events).await]), "new");
    let repeated = opened.handle.repeated().unwrap();
    let [Item::AssistantMessage { text, .. }] = &repeated[..] else {
        panic!("{repeated:?}");
    };
    assert_eq!(text, "old");
    assert_eq!(opened.handle.repeated(), Some(vec![]));
    let refused = acp("").open(earlier()).await;
    let want = "acp does not support ACP session resume";
    assert_eq!(refused.err().unwrap().0, want);
    // The events end with the program, so that the next message opens the conversation again.
    let script = format!("{LOADING}case $method in session/prompt) exit 0 ;; esac");
    let opened = acp(&script).open(opening(Config::default())).await.unwrap();
    let mut events = opened.events;
    opened.handle.prompt("1", &"x".into()).await.unwrap();
    turn(&mut events).await;
    assert_eq!(events.recv().await, None);
}

#[tokio::test]
async fn a_message_keeps_the_name_that_the_app_gave_it() {
    let script =
        "case $method in session/prompt) answer '{\"stopReason\":\"end_turn\"}'; continue ;; esac";
    let opened = open(script, Config::default()).await;
    let mut events = opened.events;
    let note = json!({ "type": "text", "text": ", with words" });
    let prompt = Prompt {
        ids: vec!["one".into()],
        ..Prompt::new("Look", vec![], vec![note])
    };
    opened.handle.prompt("1", &prompt).await.unwrap();
    let (events, _) = turn(&mut events).await;
    let named = What::Named {
        messages: vec!["one".into()],
        name: "one".into(),
        text: "Look, with words".into(),
    };
    assert!(events.iter().any(|event| event.what == named), "{events:?}");
}

#[tokio::test]
async fn commands_can_come_little_by_little() {
    let command = |name: &str| {
        format!(
            "update '{{\"sessionUpdate\":\"available_commands_update\",\"availableCommands\":\
             [{{\"name\":\"{name}\",\"description\":\"D\",\"input\":{{\"hint\":\"H\"}}}}]}}'"
        )
    };
    let script = format!(
        "case $method in session/new) answer '{{\"sessionId\":\"s\"}}'; {}; sleep 0.2; {}; \
         continue ;; esac",
        command("one"),
        command("two")
    );
    let opened = open(&script, Config::default()).await;
    let commands = opened.handle.commands().await.unwrap().unwrap();
    let names: Vec<_> = commands
        .iter()
        .map(|c| (&*c.name, &*c.argument_hint))
        .collect();
    assert_eq!(names, [("two", "H")]);
}

#[tokio::test]
async fn the_agent_can_change_what_it_offers() {
    let script = r#"case $method in session/prompt) update '{"sessionUpdate":"config_option_update","configOptions":[
        {"id":"m","category":"mode","type":"select","currentValue":"b","options":[{"value":"b","name":"B"}]},
        {"id":"e","category":"thought_level","type":"select","currentValue":"max","options":[{"value":"max","name":"Max"}]}]}' | tr -d '\n'; echo ;; esac"#;
    let Opened {
        mut events, handle, ..
    } = open(script, Config::default()).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    let (happened, _) = turn(&mut events).await;
    let what: Vec<_> = happened.into_iter().map(|event| event.what).collect();
    let mode = Mode {
        id: "b".into(),
        label: "B".into(),
        description: None,
        icon: None,
        color_tier: None,
        permission_tier: None,
        unattended: None,
    };
    let want = [
        What::Mode("b".into()),
        What::Modes(vec![mode]),
        What::Thinking(Some("max".into())),
    ];
    assert_eq!(what[..3], want);
}

/// Paseo leaves the agent as it is, although nobody could choose this mode any more.
#[tokio::test]
async fn an_agent_keeps_a_mode_that_is_no_longer_offered() {
    let script = r#"case $method in
  session/new) answer '{"sessionId":"s","configOptions":[{"id":"m","category":"mode","type":"select","currentValue":"plan","options":[{"value":"ask","name":"Ask"},{"value":"plan","name":"Plan"}]}]}' ;;
  session/prompt) update '{"sessionUpdate":"config_option_update","configOptions":[{"id":"m","category":"mode","type":"select","currentValue":"plan","options":[{"value":"ask","name":"Ask"}]}]}' ;;
esac"#;
    let mut opened = open(script, Config::default()).await;
    assert_eq!(opened.session.mode.as_deref(), Some("plan"));
    assert_eq!(opened.session.modes.len(), 2);
    opened.handle.prompt("t", &"hi".into()).await.unwrap();
    let (events, outcome) = turn(&mut opened.events).await;
    assert_eq!(outcome, completed());
    let left = events.iter().find_map(|event| match &event.what {
        What::Modes(modes) => Some(modes.iter().map(|mode| &*mode.id).collect::<Vec<_>>()),
        _ => None,
    });
    assert_eq!(left, Some(vec!["ask"]));
    let modes = events.iter().filter_map(|event| match &event.what {
        What::Mode(mode) => Some(&**mode),
        _ => None,
    });
    assert!(modes.into_iter().all(|mode| mode == "plan"));
}

#[tokio::test]
async fn the_agent_can_run_commands_through_the_daemon() {
    let script = r#"case $method in
        session/prompt) turn=$id; say '"id":"run","method":"terminal/create","params":{"command":"echo $PASEO_AGENT_ID"}'; continue ;;
        reply) case $line in
          *terminalId*) t=${line#*terminalId\":\"}; t=${t%%\"*}
            say "\"id\":\"wait\",\"method\":\"terminal/wait_for_exit\",\"params\":{\"terminalId\":\"$t\"}" ;;
          *'"wait"'*) update "{\"sessionUpdate\":\"tool_call\",\"toolCallId\":\"t\",\"title\":\"T\",\"kind\":\"execute\",\"status\":\"completed\",\"content\":[{\"type\":\"terminal\",\"terminalId\":\"$t\"}]}"
            say '"id":"no","method":"terminal/other","params":{}' ;;
          *) text "$(printf %s "$line" | tr -d '"\\\\')" ; id=$turn; answer '{}' ;;
        esac; continue ;; esac"#;
    let Opened {
        mut events, handle, ..
    } = open(script, Config::default()).await;
    handle.prompt("1", &"x".into()).await.unwrap();
    let (happened, _) = turn(&mut events).await;
    let What::Item(Item::ToolCall(tool)) = &happened[0].what else {
        panic!("{happened:?}")
    };
    let want = json!({ "type": "shell", "command": "T", "output": "a\n", "exitCode": 0 });
    assert_eq!(tool.detail, want);
    assert!(
        said(&happened).contains("code:-32601"),
        "{}",
        said(&happened)
    );
    handle.close().await;
}

#[test]
fn wrong_options_are_refused() {
    let issue = |options: Value| check(options.as_object().unwrap()).unwrap_err().0;
    assert_eq!(
        issue(json!({ "clientCapabilities": { "fs": "invalid" }, "other": 1 })),
        "Invalid providerOptions for 'acp': providerOptions.clientCapabilities.fs: Invalid input: \
         expected object, received string"
    );
    check(json!({ "other": 1 }).as_object().unwrap()).unwrap();
    let own =
        json!({ "clientCapabilities": { "fs": { "readTextFile": true }, "terminal": false } });
    let want = json!({
        "fs": { "readTextFile": true, "writeTextFile": false }, "terminal": false,
    });
    assert_eq!(abilities(own.as_object().unwrap()), want);
}
