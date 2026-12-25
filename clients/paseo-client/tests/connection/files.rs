//! Lives through random stories of open files that the original app lived through, and has to ask for
//! the same and tell the same.
//!
//! `clients/compare/record-files.mjs` made them.

use std::sync::{Arc, Mutex};

use paseo_client::files::FileKind;
use paseo_client::files::open::{Done, FileId, News, OpenFiles, Shown, Trouble};
use paseo_client::time::Moment;
use paseo_client::{Connection, Effect};
use serde::Deserialize;
use serde_json::Value;

use crate::support::{Did, Rig, settings};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    act: Act,
    /// What the original asked for, and what it told.
    asked: Vec<String>,
    told: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "act", rename_all = "snake_case")]
enum Act {
    Wait {
        time: u64,
    },
    Connect,
    Opened {
        socket: usize,
    },
    Closed {
        socket: usize,
        code: u16,
        reason: String,
    },
    Say {
        socket: usize,
        text: String,
    },
    Open {
        path: String,
    },
    Look {
        view: usize,
        looks: bool,
    },
    Retry {
        view: usize,
    },
    Read {
        view: usize,
        as_text: bool,
    },
    Write {
        view: usize,
        text: String,
        as_text: bool,
        force: bool,
    },
    Hold {
        view: usize,
    },
    Resume {
        hold: usize,
    },
    Close {
        view: usize,
    },
}

type Told = Arc<Mutex<Vec<String>>>;

struct App {
    rig: Rig,
    requests: Vec<String>,
    views: Vec<FileId>,
    holds: Vec<FileId>,
    jobs: usize,
}

impl App {
    fn does(&mut self, act: impl FnOnce(&mut OpenFiles, &mut Connection, Moment)) {
        self.rig.does_with_files(act);
    }

    /// Writes down what comes of a job.
    fn job<T>(&mut self, show: impl FnOnce(T) -> String + Send + 'static) -> Done<T> {
        let (told, number): (Told, _) = (self.rig.told.clone(), self.jobs);
        self.jobs += 1;
        Box::new(move |result: Result<T, Trouble>| {
            let line = match result {
                Ok(value) => format!("{number} {}", show(value)),
                Err(trouble) => format!("{number} failed: {trouble}"),
            };
            told.lock().unwrap().push(line);
        })
    }

    fn act(&mut self, act: &Act) {
        match act {
            Act::Wait { time } => self.rig.advance(*time),
            Act::Connect => self.rig.connect(),
            Act::Opened { socket } => self.rig.open(*socket),
            Act::Closed {
                socket,
                code,
                reason,
            } => self.rig.close(*socket, Some(*code), reason),
            Act::Say { socket, text } => {
                let mut text = text.clone();
                // From the last one, because the first is also the start of the tenth.
                for (number, id) in self.requests.iter().enumerate().rev() {
                    text = text.replace(&format!("request-{number}\""), &format!("{id}\""));
                }
                let message: Value = serde_json::from_str(&text).unwrap();
                self.rig.say(*socket, &message["message"]);
            }
            Act::Open { path } => {
                let (id, told) = (FileId::unique(), self.rig.told.clone());
                let number = self.views.len();
                self.views.push(id);
                self.does(|files, _, _| {
                    files.open(id, "/repo", path, move |news| {
                        let line = format!("view {number} {}", describe(&news));
                        told.lock().unwrap().push(line);
                    });
                });
            }
            Act::Look { view, looks } => {
                let id = self.views[*view];
                self.does(|files, connection, now| files.look(now, connection, id, *looks));
            }
            Act::Retry { view } => {
                let id = self.views[*view];
                self.does(|files, connection, now| files.retry(now, connection, id));
            }
            Act::Read { view, as_text } => {
                let id = self.views[*view];
                if *as_text {
                    let done = self.job(|text| Value::from(text).to_string());
                    self.does(|files, connection, now| files.read_text(now, connection, id, done));
                } else {
                    let done = self.job(|read: paseo_client::files::FileRead| {
                        let bytes: Vec<_> = read.bytes.iter().map(u8::to_string).collect();
                        bytes.join(",")
                    });
                    self.does(|files, connection, now| files.read_bytes(now, connection, id, done));
                }
            }
            Act::Write {
                view,
                text,
                as_text,
                force,
            } => {
                let (id, done) = (self.views[*view], self.job(|()| "ok".into()));
                self.does(|files, connection, now| {
                    if *as_text {
                        files.write_text(now, connection, id, text, *force, done);
                    } else {
                        let bytes = text.as_bytes().into();
                        files.write_bytes(now, connection, id, bytes, *force, done);
                    }
                });
            }
            Act::Hold { view } => {
                let id = self.views[*view];
                self.holds.push(id);
                self.does(|files, _, _| files.hold(id));
            }
            Act::Resume { hold } => {
                let id = self.holds[*hold];
                self.does(|files, connection, now| files.resume(now, connection, id));
            }
            Act::Close { view } => {
                let id = self.views[*view];
                self.does(|files, connection, now| files.close(now, connection, id));
            }
        }
    }

    /// What was asked for and what was told, in the words of the recording.
    fn tell(&mut self) -> (Vec<String>, Vec<String>) {
        let (mut asked, mut told) = (vec![], vec![]);
        for (_, did) in std::mem::take(&mut self.rig.did) {
            match did {
                Did::Told(line) => told.push(line),
                Did::Send(_, message) if message["type"] == "session" => {
                    asked.push(message["message"].clone());
                }
                Did::Effect(Effect::Answer(..) | Effect::File(..)) => {
                    panic!("an answer that nobody took")
                }
                _ => {}
            }
        }
        // Like in the recording, only what one view was told keeps its order.
        told.sort_by_key(|line| {
            let view = line.strip_prefix("view ");
            let number = view.unwrap_or(line).split(' ').next().unwrap();
            (view.is_none(), number.parse::<usize>().unwrap())
        });
        // And the end of a subscription comes last.
        asked.sort_by_key(|asked| asked["type"] == "subscription.release.request");
        let ids = asked.iter().map(|asked| asked["requestId"].as_str());
        self.requests.extend(ids.map(|id| id.unwrap().to_owned()));
        (asked.iter().map(words).collect(), told)
    }
}

fn words(asked: &Value) -> String {
    let text = |name: &str| asked[name].as_str().map(String::from);
    let content = text("content").map(|_| asked["content"].to_string());
    let words = [
        text("type"),
        text("path"),
        content,
        text("contentEncoding"),
        text("expectedModifiedAt"),
        text("expectedRevision"),
        text("subscriptionId"),
    ];
    words.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

fn describe(news: &News) -> String {
    let shown = match news {
        News::Shown(shown) => shown,
        News::Changed => return "is changed".into(),
        News::Deleted => return "is deleted".into(),
    };
    match shown {
        Shown::Loading => "loading".into(),
        Shown::Missing => "missing".into(),
        Shown::Failed(error) => format!("error {error}"),
        Shown::Ready(about) => {
            let kind = match about.kind {
                FileKind::Text => "text",
                FileKind::Image => "image",
                FileKind::Binary => "binary",
            };
            let revision = about.revision.iter().map(|revision| format!(" {revision}"));
            let revision: String = revision.collect();
            let (mime, size, modified_at) = (&about.mime, about.size, &about.modified_at);
            format!("ready {kind} {mime} {size} {modified_at}{revision}")
        }
    }
}

#[test]
fn open_files_do_what_the_original_did() {
    compare(include_str!("../original-open.jsonl"));
}

#[test]
#[ignore = "takes new stories from clients/compare/record-files.mjs"]
fn new_open_files_go_the_same_way() {
    let file = std::env::var("PASEO_STORIES").unwrap();
    compare(&std::fs::read_to_string(file).unwrap());
}

fn compare(stories: &str) {
    let mut failed = String::new();
    let mut failures = 0;
    for story in stories.lines() {
        let story: Story = serde_json::from_str(story).unwrap();
        let mut settings = settings();
        settings.checks_regularly = false;
        let mut app = App {
            rig: Rig::new(settings),
            requests: vec![],
            views: vec![],
            holds: vec![],
            jobs: 0,
        };
        for (place, step) in story.steps.iter().enumerate() {
            app.act(&step.act);
            let (ours, theirs) = (app.tell(), (step.asked.clone(), step.told.clone()));
            if ours != theirs {
                failures += 1;
                if failures <= 3 {
                    let (seed, act) = (story.seed, &step.act);
                    failed += &format!(
                        "\n{seed}, step {place}: {act:?}\n  original {theirs:?}\n  port     {ours:?}"
                    );
                }
                break;
            }
        }
    }
    assert!(failures == 0, "{failures} stories go another way:{failed}");
}
