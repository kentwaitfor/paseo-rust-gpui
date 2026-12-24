//! Whole conversations with a scripted program. The real one is never started.

use std::collections::BTreeMap;

use paseo_core::agents::{Change, Config, Outcome};
use paseo_core::timeline::Item;

use super::*;
use crate::adapters::acp::tests::{PROGRAM as SCRIPTED, opening, said, turn};
use crate::providers::What;

/// Says which version it is, like the real program.
const VERSION: &str = r#"if [ "$2" = --version ]; then echo "$SAYS"; exit; fi"#;

/// Two models, and only the present one's levels.
const OFFER: &str = r#"
options() {
  level=
  case $model in a) level='{"id":"level","category":"thought_level","type":"select","currentValue":"low",
"options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]},' ;; esac
  options="[{\"id\":\"model\",\"category\":\"model\",\"type\":\"select\",\"currentValue\":\"$model\",
\"options\":[{\"value\":\"a\",\"name\":\"A\"},{\"value\":\"b\",\"name\":\"B\"}]},$level
{\"id\":\"mode\",\"category\":\"mode\",\"type\":\"select\",\"currentValue\":\"default\",
\"options\":[{\"value\":\"default\",\"name\":\"Default\"},{\"value\":\"plan\",\"name\":\"Plan\"}]}]"
  printf '{"jsonrpc":"2.0","id":%s,"result":{"sessionId":"s","configOptions":%s}}' "$id" "$options" | tr -d '\n'; echo
}
model=${model:-a}
case $method in
  session/new | session/load) options; method=reply ;;
  session/set_config_option)
    case $line in
      *'"value":"nope"'*) refuse '{"code":-32602,"message":"no such value"}' ;;
      *'"value":"b"'*) model=b; options ;;
      *'"value":"a"'*) model=a; options ;;
      *) options ;;
    esac
    method=reply ;;
esac
"#;

fn antigravity(says: &str, script: &str) -> Antigravity {
    let program = format!("{VERSION}\n{SCRIPTED}");
    let command = ["/bin/sh", "-c", &program, "agy", script, PROGRAM[1]];
    let environment = BTreeMap::from([("SAYS".into(), says.into())]);
    let command = command.map(str::to_owned).to_vec();
    Antigravity::new(Some(command), environment, "")
}

async fn open(script: &str) -> Opened {
    let opening = opening(Config::default());
    antigravity("", script).open(opening).await.unwrap()
}

async fn refused(script: &str, config: Config) -> String {
    let opened = antigravity("", script).open(opening(config)).await;
    opened.err().expect("it opens").0
}

#[tokio::test]
async fn the_catalog_has_the_levels_of_every_model() {
    let agent = antigravity("agy 1.5.1", OFFER);
    let catalog = agent.catalog("/").await.unwrap().unwrap();
    let levels = |at: usize| catalog.models[at].thinking.len();
    assert_eq!((levels(0), levels(1)), (2, 0));
    assert_eq!(catalog.models[0].default_thinking.as_deref(), Some("low"));
    assert_eq!(catalog.modes[1].icon.as_deref(), Some("ShieldEllipsis"));
}

#[tokio::test]
async fn an_old_program_or_none_is_not_offered() {
    let says = async |says: &str| {
        let catalog = antigravity(says, OFFER).catalog("/").await;
        catalog.unwrap_err().0
    };
    let old = says("1.5.0").await;
    assert!(
        old.starts_with("Antigravity CLI 1.5.0 is older than 1.5.1."),
        "{old}"
    );
    assert!(
        says("")
            .await
            .starts_with("Antigravity CLI did not report its version.")
    );
    let nowhere = Antigravity::new(Some(vec!["/nowhere/agy".into()]), BTreeMap::new(), "");
    assert_eq!(nowhere.catalog("/").await, Ok(None));
    let opened = nowhere.open(opening(Config::default())).await;
    let want = "Provider 'antigravity' is not available";
    assert_eq!(opened.err().unwrap().0, want);
}

/// They can have secrets in them.
#[tokio::test]
async fn the_tool_servers_are_not_saved_with_a_conversation() {
    let server = json!({ "type": "http", "url": "http://x", "headers": { "a": "hidden" } });
    let config = Config {
        tool_servers: serde_json::from_value(json!({ "own": server })).unwrap(),
        ..Config::default()
    };
    let opened = antigravity("", OFFER).open(opening(config)).await;
    let session = opened.unwrap().session;
    assert!(!format!("{session:?}").contains("hidden"));
}

#[tokio::test]
async fn a_conversation_answers_and_can_be_opened_again() {
    let Opened {
        session,
        mut events,
        handle,
    } = open(OFFER).await;
    let id = r#"plugin:{"version":1,"data":{"sessionId":"s"}}"#;
    assert_eq!(session.id, id);
    assert_eq!(session.model.as_deref(), Some("a"));
    handle.prompt("1", &"hello".into()).await.unwrap();
    let (happened, outcome) = turn(&mut events).await;
    assert_eq!(said(&happened), "echo");
    assert!(matches!(outcome, Outcome::Completed { .. }));
    handle.close().await;
    assert!(handle.is_over());

    let script = format!(
        "case $method in session/load) case $line in *'\"sessionId\":\"s\"'*) text old ;; esac ;; esac\n{OFFER}"
    );
    let again = Opening {
        resume: Some(session),
        ..opening(Config::default())
    };
    let mut opened = antigravity("", &script).open(again).await.unwrap();
    assert_eq!(opened.session.id, id);
    opened.handle.prompt("2", &"hello".into()).await.unwrap();
    let (happened, _) = turn(&mut opened.events).await;
    assert_eq!(
        said(&happened),
        "echo",
        "the daemon has the old rows already"
    );

    let past = antigravity("", &script)
        .past(id, "/")
        .await
        .unwrap()
        .unwrap();
    let rows: Vec<_> = past
        .rows
        .iter()
        .map(|row| row.item.streamed_text())
        .collect();
    assert_eq!(rows, [Some("old")]);
}

#[test]
fn older_names_of_a_conversation_are_known() {
    let old = r#"plugin:{"version":1,"data":{"conversationId":"c"}}"#;
    assert_eq!(native(old).as_deref(), Some("c"));
    assert_eq!(native(&handle("a\"b")).as_deref(), Some("a\"b"));
    assert_eq!(native("c"), None);
    assert_eq!(native(r#"plugin:{"data":{}}"#), None);
}

#[tokio::test]
async fn the_users_choices_reach_the_program() {
    let config = |mode: &str, model: &str| Config {
        mode: Some(mode.into()),
        model: Some(model.into()),
        ..Config::default()
    };
    let want = "Invalid mode 'x' for provider 'antigravity'. Available modes: default, plan";
    assert_eq!(refused(OFFER, config("x", "a")).await, want);
    assert_eq!(
        refused(OFFER, config("plan", "nope")).await,
        "no such value"
    );

    let opened = open(OFFER).await;
    let model = Change::Model(Some("b".into()));
    let changed = opened.handle.change(&model).await.unwrap();
    assert_eq!(changed.besides, [Change::Thinking(None)]);
    let high = Change::Thinking(Some("high".into()));
    let error = opened.handle.change(&high);
    let want = "ACP session does not expose thinking configuration";
    assert_eq!(error.await.unwrap_err().0, want);
    // Paseo once had a model of its own for every level.
    let old = Change::Model(Some("a-high".into()));
    let changed = opened.handle.change(&old).await.unwrap();
    assert!(changed.besides.contains(&Change::Model(Some("a".into()))));
}

#[tokio::test]
async fn instructions_go_only_to_a_program_that_takes_them() {
    let echo = "case $method in session/new) case $line in *'be brief'*) told=yes ;; *) told=no ;; esac ;; \
                session/prompt) text \"$told\"; answer '{\"stopReason\":\"end_turn\"}'; method=reply ;; esac";
    let takes = r#"case $method in initialize)
        answer '{"agentCapabilities":{"_meta":{"antigravity":{"systemPrompt":{"append":true}}}}}'
        method=reply ;; esac"#;
    for (script, want) in [(format!("{takes}\n{echo}"), "yes"), (echo.into(), "no")] {
        let config = Config {
            instructions: Some("be brief".into()),
            ..Config::default()
        };
        let opened = antigravity("", &script).open(opening(config)).await;
        let mut opened = opened.unwrap();
        opened.handle.prompt("1", &"x".into()).await.unwrap();
        assert_eq!(said(&turn(&mut opened.events).await.0), want);
    }
}

const COMMAND: &str = r#"case $method in session/prompt)
    update '{"sessionUpdate":"tool_call","toolCallId":"t","name":"run_command","status":"in_progress"}'
    answer '{"stopReason":"end_turn"}'; method=reply ;; esac"#;

#[tokio::test]
async fn a_command_in_the_background_is_stopped_with_the_program() {
    let mut opened = open(COMMAND).await;
    opened.handle.prompt("1", &"x".into()).await.unwrap();
    let row = loop {
        let event = opened.events.recv().await.unwrap();
        if let What::Item(Item::ToolCall(call)) = event.what {
            break call;
        }
    };
    assert_eq!(row.call_id, "t");
    // The turn takes a message only once its own is answered.
    let taken = async {
        while !opened.handle.steer("1", &"more".into()).await.unwrap() {
            tokio::task::yield_now().await;
        }
    };
    let taken = tokio::time::timeout(Duration::from_secs(20), taken).await;
    assert!(taken.is_ok());
    opened.handle.interrupt("1").await.unwrap();
    let (_, outcome) = turn(&mut opened.events).await;
    assert!(matches!(outcome, Outcome::Canceled { .. }), "{outcome:?}");
    assert!(opened.handle.is_over());
    assert_eq!(opened.events.recv().await, None);
}

#[tokio::test]
async fn a_program_that_ends_says_how() {
    let mut opened = open("case $method in session/prompt) exit 3 ;; esac").await;
    opened.handle.prompt("1", &"x".into()).await.unwrap();
    let (_, outcome) = turn(&mut opened.events).await;
    let want = Outcome::Failed {
        error: "ACP process exited (3)".into(),
        code: None,
        details: None,
    };
    assert_eq!(outcome, want);
    assert_eq!(opened.events.recv().await, None);
}

#[tokio::test]
async fn earlier_conversations_are_listed_newest_first() {
    let list = r#"case $method in
      initialize) answer '{"agentCapabilities":{"sessionCapabilities":{"list":{}}}}'; method=reply ;;
      session/list) case $line in
        *cursor*) answer '{"sessions":[{"sessionId":"new","cwd":"/w","updatedAt":"2026-02-01T00:00:00Z"}]}' ;;
        *) answer '{"sessions":[{"sessionId":"old","cwd":"/w","updatedAt":"2026-01-01T00:00:00Z"}],"nextCursor":"c"}' ;;
      esac; method=reply ;; esac"#;
    let search = Search {
        cwd: None,
        limit: 5,
        scan: 15,
    };
    let agent = antigravity("", list);
    let found = agent.earlier(search.clone()).await.unwrap().unwrap();
    let ids: Vec<_> = found.iter().filter_map(|one| native(&one.id)).collect();
    assert_eq!(ids, ["new", "old"]);
    assert_eq!(found[0].changed_at, "2026-02-01T00:00:00.000Z");
    assert_eq!(antigravity("", "").earlier(search).await, Ok(None));
}
