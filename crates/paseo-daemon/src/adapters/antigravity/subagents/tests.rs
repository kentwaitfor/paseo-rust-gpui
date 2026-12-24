use std::fs::OpenOptions;
use std::io::Write;

use super::*;

/// The files of a conversation, and who reads them.
struct Told {
    folder: PathBuf,
    subagents: Subagents,
    now: Instant,
}

impl Drop for Told {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.folder).ok();
    }
}

fn new_folder() -> PathBuf {
    std::env::temp_dir().join(format!("paseo-antigravity-{}", uuid::Uuid::new_v4()))
}

fn write(folder: &std::path::Path, agent: &str, steps: &[Value]) {
    let file = transcript::file_of(folder, agent);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut file = OpenOptions::new().create(true).append(true).open(file);
    for step in steps {
        writeln!(file.as_mut().unwrap(), "{step}").unwrap();
    }
}

fn calls(calls: &[(&str, Value)]) -> Value {
    let calls = calls.iter();
    let calls = calls.map(|(name, input)| json!({ "name": name, "args": input }));
    json!({ "type": "PLANNER_RESPONSE", "tool_calls": calls.collect::<Vec<_>>() })
}

fn says(text: &str) -> Value {
    json!({ "type": "PLANNER_RESPONSE", "content": text })
}

fn gives(text: &str) -> Value {
    json!({ "type": "GENERIC", "content": format!("Created At: 2026-01-01T00:00:00Z\n{text}") })
}

fn starts(helper: &str) -> [Value; 2] {
    let made = json!({ "conversationId": helper });
    let input = json!({ "Role": format!("\"{helper}\""), "Prompt": "\"Work\"" });
    [
        calls(&[("invoke_subagent", input)]),
        gives(&format!("Created the following subagent:\n{made}\n")),
    ]
}

fn kills(helper: &str) -> [Value; 2] {
    let input = json!({ "Action": "kill", "ConversationIds": [helper] });
    [calls(&[("manage_subagents", input)]), gives("Killed")]
}

/// A message at this second.
fn message(second: u8, sender: &str, text: &str) -> Value {
    let head = format!("timestamp=2026-01-01T00:00:{second:02}Z sender={sender}");
    let text = format!("<SYSTEM_MESSAGE>\n[Message] {head} content={text}\n</SYSTEM_MESSAGE>");
    json!({ "type": "SYSTEM_MESSAGE", "content": text })
}

fn idle(second: u8, helper: &str) -> Value {
    message(
        second,
        "system",
        &format!("Subagent {helper} has gone idle."),
    )
}

fn tool(id: &str, name: &str, status: &str, input: Value) -> Tool {
    let update = json!({ "name": name, "status": status, "rawInput": input });
    Tool::new(id, &update, None)
}

fn invoke(id: &str, helper: &str, status: &str) -> Tool {
    let input = json!({ "Role": helper, "Prompt": "Work" });
    tool(id, "invoke_subagent", status, input)
}

impl Told {
    fn new() -> Self {
        Self::after(new_folder(), vec![])
    }

    fn after(folder: PathBuf, repeated: Vec<Tool>) -> Self {
        let now = Instant::now();
        let subagents = Subagents::new(folder.clone(), "main", "/work", repeated, now);
        Self {
            subagents: subagents.unwrap(),
            folder,
            now,
        }
    }

    fn write(&self, agent: &str, steps: &[Value]) {
        write(&self.folder, agent, steps);
    }

    /// The agent's turn ends, which is a reason to look at the files.
    fn look(&mut self) -> Vec<String> {
        self.subagents.turn_ended(ToolStatus::Completed, self.now);
        self.news()
    }

    fn tool(&mut self, tool: &Tool) -> Vec<String> {
        self.subagents.tool(tool, self.now);
        self.news()
    }

    /// What clients got since the last time, in short.
    fn news(&mut self) -> Vec<String> {
        let short = |what| match what {
            What::Subagent(Change::Described(about)) => match about.title {
                Some(_) => {
                    let above = about.parent_subagent_id.flatten().unwrap_or("main".into());
                    let call = about.tool_call_id.flatten().unwrap_or_default();
                    format!("{} is new under {above} {call}", about.id)
                }
                None => format!("{} {:?}", about.id, about.status.unwrap()),
            },
            What::Subagent(Change::Item { id, item, .. }) => match item {
                Item::ToolCall(call) => format!("{id}: {} {:?}", call.name, call.status),
                Item::UserMessage { text, .. } => format!("{id}: {text}"),
                item => format!("{id}: {}", item.streamed_text().unwrap_or(item.kind())),
            },
            What::Item(Item::ToolCall(call)) => {
                let helper = &call.detail["childSessionId"];
                format!("{} {:?} {helper}", call.call_id, call.status)
            }
            _ => "something else".into(),
        };
        self.subagents.take().into_iter().map(short).collect()
    }
}

#[test]
fn follows_a_helper_until_it_is_done() {
    let mut told = Told::new();
    assert_eq!(told.tool(&invoke("i", "a", "in_progress")), [""; 0]);
    // It is not in the files yet.
    assert!(told.subagents.work_at().is_some());
    told.write("main", &starts("a"));
    let run = calls(&[("run_command", json!({ "CommandLine": "\"ls\"" }))]);
    told.write("a", &[run]);
    told.now += PAUSE;
    told.subagents.work(told.now);
    let news = [
        "a is new under main i",
        "a Running",
        "i Running \"a\"",
        "a: run_command Running",
    ];
    assert_eq!(told.news(), news);
    told.write("a", &[gives("x"), says("Done")]);
    told.write("main", &[idle(1, "a")]);
    told.now += PAUSE;
    told.subagents.work(told.now);
    let news = ["a: run_command Completed", "a: Done", "a Completed"];
    assert_eq!(told.news(), news);
    assert_eq!(
        told.tool(&invoke("i", "a", "completed")),
        ["i Completed \"a\""]
    );
    // Nobody works any more.
    assert_eq!(told.subagents.work_at(), None);
}

#[test]
fn stops_waiting_for_a_helper_that_never_shows_up() {
    let mut told = Told::new();
    told.tool(&invoke("i", "a", "completed"));
    assert!(told.subagents.work_at().is_some());
    told.now += LATE;
    told.subagents.work(told.now);
    assert_eq!(told.subagents.work_at(), None);
}

#[test]
fn a_helper_belongs_to_the_call_that_did_not_fail() {
    let mut told = Told::new();
    told.tool(&invoke("first", "a", "failed"));
    told.tool(&invoke("second", "a", "in_progress"));
    told.write("main", &starts("a"));
    assert!(told.look().contains(&"a is new under main second".into()));
}

#[test]
fn a_call_finds_a_helper_that_was_there_before_it() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    assert_eq!(told.look(), ["a is new under main ", "a Running"]);
    let other = invoke("other", "b", "in_progress");
    assert_eq!(told.tool(&other), [""; 0]);
    let news = told.tool(&invoke("i", "a", "in_progress"));
    assert_eq!(news, ["i Running \"a\""]);
}

#[test]
fn a_helper_can_have_helpers() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.write("a", &starts("b"));
    told.write("b", &[says("From b")]);
    let news = told.look();
    assert!(news.contains(&"b is new under a a:call:0:0".into()));
    assert_eq!(news.last().unwrap(), "b: From b");
    // Its message ends its turn.
    told.write("a", &[message(1, "b", "Ready")]);
    assert_eq!(told.look(), ["b Completed"]);
}

#[test]
fn a_message_wakes_a_helper_only_once() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.write("a", &[says("First")]);
    told.write("main", &[idle(1, "a")]);
    told.look();
    let send = json!({ "Recipient": "a", "Message": "Again" });
    let send = tool("s", "send_message", "completed", send);
    assert_eq!(told.tool(&send), ["a Running"]);
    told.write("a", &[message(2, "main", "Again"), says("Second")]);
    told.write("main", &[idle(3, "a")]);
    assert_eq!(told.look(), ["a: Again", "a: Second", "a Completed"]);
    // The program repeats the call.
    assert_eq!(told.tool(&send), [""; 0]);
}

#[test]
fn an_answer_that_is_there_already_needs_no_other_turn() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.write("a", &[says("First"), idle(1, "a")]);
    told.look();
    told.write("a", &[message(2, "main", "Again"), says("Second")]);
    told.write("a", &[idle(3, "a")]);
    let send = json!({ "Recipient": "a", "Message": "Again" });
    let news = told.tool(&tool("s", "send_message", "completed", send));
    assert_eq!(news, ["a Running", "a: Again", "a: Second", "a Completed"]);
}

#[test]
fn an_old_notice_does_not_end_the_next_turn() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.write("a", &[says("First")]);
    told.look();
    let read = calls(&[("read_file", json!({ "Path": "\"/x\"" }))]);
    told.write("a", &[message(2, "main", "Again"), read]);
    told.write("main", &[idle(1, "a")]);
    let news = [
        "a Completed",
        "a Running",
        "a: Again",
        "a: read_file Running",
    ];
    assert_eq!(told.look(), news);
    assert!(told.subagents.work_at().is_some());
    told.write("a", &[gives("x"), says("Second")]);
    told.write("main", &[idle(3, "a")]);
    assert_eq!(told.look().last().unwrap(), "a Completed");
}

#[test]
fn a_list_tells_who_is_done() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.write("a", &[says("First")]);
    told.look();
    let list = calls(&[("manage_subagents", json!({ "Action": "\"list\"" }))]);
    let answer = r#"You have 1 active subagent(s):
[{"conversationId":"a","state":"idle"}]"#;
    told.write("main", &[list, gives(answer)]);
    assert_eq!(told.look(), ["a Completed"]);
}

#[test]
fn a_killed_helper_takes_its_own_ones_along() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.write("a", &starts("b"));
    let run = calls(&[("run_command", json!({ "CommandLine": "\"ls\"" }))]);
    told.write("b", &[run]);
    told.look();
    told.write("main", &kills("a"));
    let news = told.look();
    assert!(news.contains(&"b: run_command Canceled".into()));
    assert_eq!(news.last().unwrap(), "a Canceled");
    // What it writes after that does not count.
    told.write("a", &starts("c"));
    assert_eq!(told.look(), [""; 0]);
}

#[test]
fn a_helper_that_kills_itself_is_not_read_on() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.look();
    told.write("a", &[kills("a"), starts("b")].concat());
    assert!(!told.look().iter().any(|news| news.starts_with("b ")));
}

#[test]
fn a_kill_that_was_refused_ends_nobody() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.look();
    let [ask, mut answer] = kills("a");
    answer["status"] = "CANCELED".into();
    told.write("main", &[ask, answer]);
    assert_eq!(told.look(), [""; 0]);
}

#[test]
fn killing_all_spares_those_that_come_later() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.look();
    told.write("main", &starts("b"));
    let kill = json!({ "Action": "kill_all" });
    let news = told.tool(&tool("k", "manage_subagents", "completed", kill));
    assert!(news.contains(&"a Canceled".into()));
    assert!(!news.contains(&"b Canceled".into()));
}

#[test]
fn a_long_story_is_cut_but_its_end_is_not() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    let run = calls(&[("run_command", json!({ "CommandLine": "\"ls\"" }))]);
    told.write("a", &[run, gives(&"x".repeat(MOST_BYTES)), says("More")]);
    told.write("a", &[says(&"y".repeat(MOST_BYTES)), idle(1, "a")]);
    let news = told.look();
    assert!(news.contains(&"a: run_command Completed".into()));
    assert_eq!(news.last().unwrap(), "a Completed");
    assert!(news.iter().all(|news| news.len() < 100));
}

#[test]
fn earlier_helpers_are_done_and_can_be_woken() {
    let folder = new_folder();
    write(&folder, "main", &starts("a"));
    let run = calls(&[("run_command", json!({ "CommandLine": "\"ls\"" }))]);
    write(&folder, "a", &[run]);
    let mut told = Told::after(folder, vec![invoke("i", "a", "completed")]);
    let news = [
        "a is new under main i",
        "a Running",
        "i Completed \"a\"",
        "a: run_command Running",
        "a: run_command Canceled",
        "a Completed",
    ];
    assert_eq!(told.news(), news);
    assert_eq!(told.subagents.work_at(), None);
    let send = json!({ "Recipient": "a", "Message": "Again" });
    let send = tool("s", "send_message", "completed", send);
    assert_eq!(told.tool(&send), ["a Running"]);
}

#[test]
fn nobody_follows_helpers_after_the_end() {
    let mut told = Told::new();
    told.write("main", &starts("a"));
    told.look();
    told.subagents.close();
    assert_eq!(told.news(), ["a Canceled", "a Canceled"]);
    told.write("a", &[says("Late")]);
    assert_eq!(told.look(), [""; 0]);
    assert_eq!(told.subagents.work_at(), None);
}

#[test]
fn a_name_that_leaves_the_folder_is_refused() {
    let subagents = Subagents::new(new_folder(), "../x", "/work", vec![], Instant::now());
    assert!(subagents.is_none());
}
