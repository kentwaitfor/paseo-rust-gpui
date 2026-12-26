//! A made-up chat, for the tests and the pictures.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext, Entity};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};
use paseo_attachments::There;
use paseo_attachments_view::{Album, Answered, Fetched};
use paseo_chat_view::{Feed, Forks, Shows};
use paseo_client::chat::{
    Compaction, Content, Coverage, Image, Level, Notice, Picture, Position, Prompt, ProviderSwitch,
    Reply, Row, Switched, Task, TaskList, TaskNews, TaskStatus, Thought, Time, ToolCall,
    ToolStatus,
};
use paseo_client::chats::{Activity, OpenChat};
use paseo_client::directory::OpenTurn;
use paseo_client::files::{AboutFile, FileKind, FileRead, Read};
use paseo_protocol::AgentAttachment;
use serde_json::{Value, from_value, json};

/// So many milliseconds after the start of 1970, in a place without a time zone of its own.
pub fn at(millis: i64) -> Zoned {
    let time = Timestamp::from_millisecond(millis).expect("a time that there is");
    time.to_zoned(TimeZone::UTC)
}

const EPOCH: &str = "epoch";

fn row(at: i64, turn: i64, content: Content) -> Row {
    Row {
        id: format!("row-{at}"),
        position: Some(Position {
            epoch: EPOCH.into(),
            start: at,
            seq: at,
        }),
        turn: Some(format!("turn-{turn}")),
        time: Time(at * 1000),
        metrics: vec![],
        content,
    }
}

pub fn prompt(at: i64, turn: i64, text: &str) -> Row {
    let prompt = Prompt {
        text: text.into(),
        message_id: Some(format!("message-{at}")),
        ..Prompt::default()
    };
    row(at, turn, Content::Prompt(prompt))
}

const PICTURE: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#3b82f6"/><circle cx="20" cy="10" r="8" fill="#fde047"/></svg>"##;

/// It gets the same picture for every path, and for the addresses of one site.
pub fn album(cx: &mut App) -> Entity<Album> {
    let picture = || Arc::<[u8]>::from(PICTURE);
    let web = move |address: String| -> Fetched {
        let found = address.starts_with("https://pictures.test/");
        Box::pin(async move { found.then(picture) })
    };
    let daemon = move |file: There, _| -> Answered {
        let about = AboutFile {
            path: file.path,
            kind: FileKind::Image,
            mime: "image/svg+xml".into(),
            size: PICTURE.len() as u64,
            modified_at: String::new(),
            revision: None,
        };
        let bytes = picture();
        Box::pin(async move { Some(Read::File(FileRead { about, bytes })) })
    };
    cx.new(|_| Album::new(Rc::new(daemon), Rc::new(web)))
}

pub fn own_picture(name: &str) -> Image {
    Image::Own(Picture {
        id: name.into(),
        name: Some(format!("{name}.svg")),
        mime: "image/svg+xml".into(),
        bytes: PICTURE.into(),
    })
}

/// A file that the daemon has.
pub fn file(path: &str) -> AgentAttachment {
    let name = path.rsplit('/').next();
    let file = json!({
        "type": "uploaded_file",
        "id": path,
        "fileName": name,
        "mimeType": "text/plain",
        "size": 12,
        "path": path,
    });
    from_value(file).expect("a file")
}

pub fn attached(
    at: i64,
    turn: i64,
    text: &str,
    images: &[Image],
    attachments: &[AgentAttachment],
) -> Row {
    let mut own = prompt(at, turn, text);
    if let Content::Prompt(prompt) = &mut own.content {
        prompt.images = images.to_vec();
        prompt.attachments = attachments.to_vec();
    }
    own
}

pub fn reply(at: i64, turn: i64, text: &str) -> Row {
    let reply = Reply {
        text: text.into(),
        message_id: Some(format!("message-{at}")),
    };
    row(at, turn, Content::Reply(reply))
}

pub fn thought(at: i64, turn: i64, text: &str) -> Row {
    let thought = Thought {
        text: text.into(),
        is_streaming: false,
    };
    row(at, turn, Content::Thought(thought))
}

/// A tool call with details as the daemon sends them.
pub fn call(at: i64, turn: i64, name: &str, status: ToolStatus, detail: Value) -> Row {
    let call = ToolCall {
        provider: "mock".into(),
        call_id: format!("call-{at}"),
        name: name.into(),
        mcp: None,
        status,
        detail: from_value(detail).expect("details that there are"),
        metadata: None,
        agent_message: None,
    };
    row(at, turn, Content::ToolCall(Box::new(call)))
}

/// What another agent wrote. `sender` is how the daemon tells who it was.
pub fn received(at: i64, turn: i64, text: &str, sender: &Value) -> Row {
    let mut row = call(
        at,
        turn,
        "agent_message",
        ToolStatus::Completed,
        json!({ "type": "plain_text" }),
    );
    if let Content::ToolCall(call) = &mut row.content {
        let message = json!({ "event": "message", "sender": sender, "text": text });
        call.agent_message = Some(from_value(message).expect("a message"));
    }
    row
}

pub fn shell(at: i64, turn: i64, command: &str, output: &str) -> Row {
    let detail = json!({ "type": "shell", "command": command, "output": output });
    call(at, turn, "Bash", ToolStatus::Completed, detail)
}

pub fn read(at: i64, turn: i64, path: &str, content: &str) -> Row {
    let detail = json!({ "type": "read", "filePath": path, "content": content });
    call(at, turn, "Read", ToolStatus::Completed, detail)
}

/// Everything else that an agent can leave in a chat.
pub fn notes(at: i64, turn: i64) -> Vec<Row> {
    let task = |text: &str, status| Task {
        text: text.into(),
        completed: status == TaskStatus::Completed,
        id: None,
        status: Some(status),
        active_form: Some(format!("Doing: {text}")),
    };
    let notice = |level, message: &str| {
        Content::Notice(Notice {
            level,
            is_error: false,
            message: message.into(),
        })
    };
    let switched = json!({
        "type": "provider_switch",
        "fromProvider": "one",
        "toProvider": "two",
        "fromModel": "small",
        "context": {
            "includedItems": 12,
            "truncated": true,
            "charCount": 11_500,
            "budgetChars": 12_000,
            "omittedReasons": ["char_budget"],
        },
    });
    let contents = [
        Content::Tasks(TaskList {
            provider: "mock".into(),
            tasks: vec![
                task("Look at it", TaskStatus::Completed),
                task("Change it", TaskStatus::InProgress),
                task("Test it", TaskStatus::Pending),
            ],
            news: TaskNews::Started {
                task: "Change it".into(),
            },
        }),
        notice(Level::Info, "This is how it is."),
        notice(Level::Warning, "This is not quite as it should be."),
        notice(Level::Error, "This went wrong."),
        Content::Compaction(Compaction {
            is_done: true,
            is_automatic: Some(true),
            tokens_before: None,
        }),
        Content::Compaction(Compaction {
            is_done: false,
            is_automatic: None,
            tokens_before: None,
        }),
        Content::ProviderSwitch(Box::new(ProviderSwitch {
            pending: None,
            switched: Switched::Done(from_value(switched).expect("a switch")),
        })),
    ];
    let rows = (at..).zip(contents);
    rows.map(|(at, content)| row(at, turn, content)).collect()
}

/// Turns of a prompt and a reply each. The rows count from twice the first turn.
pub fn turns(turns: std::ops::Range<i64>) -> Vec<Row> {
    let turn = |turn| {
        let question = prompt(turn * 2, turn, &format!("Question {turn}"));
        let answer = format!("Answer {turn}, which is a sentence of some length. ").repeat(6);
        [question, reply(turn * 2 + 1, turn, &answer)]
    };
    turns.flat_map(turn).collect()
}

pub fn feed(rows: Vec<Row>) -> Feed {
    let start = |row: Option<&Row>| {
        row.and_then(|row| row.position.as_ref())
            .map_or(0, |at| at.start)
    };
    let mut open = OpenChat::default();
    let coverage = Coverage {
        epoch: EPOCH.into(),
        start: start(rows.first()),
        end: start(rows.last()),
        segment: None,
        islands: vec![],
    };
    open.chat.coverage = Some(coverage);
    open.chat.rows.settled = rows.into_iter().map(Arc::new).collect();
    open.is_synced = true;
    Feed {
        open: Arc::new(open),
        activity: Activity::default(),
        waits_for_permission: false,
        approvals: vec![],
        known: Arc::default(),
        rewinds: Rc::default(),
        has_outline: false,
        forks: Forks::AfterRows,
        shows: Shows::default(),
    }
}

/// The same while the last turn goes on.
pub fn working(mut feed: Feed, turn: i64, since: Duration) -> Feed {
    let since = i64::try_from(since.as_millis()).expect("not so long");
    feed.activity = Activity {
        is_working: true,
        is_stopping: false,
        turn: Some(OpenTurn {
            id: Some(format!("turn-{turn}")),
            started: Some(Time(since)),
        }),
    };
    feed
}

pub fn change(feed: &Feed, change: impl FnOnce(&mut OpenChat)) -> Feed {
    let mut feed = feed.clone();
    change(Arc::make_mut(&mut feed.open));
    feed
}
