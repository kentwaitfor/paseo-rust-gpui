//! Goes through random stories of importing sessions, which has to show the same as the original
//! app.
//!
//! `clients/compare/record-importing.mjs` made them.

use paseo_client::chat::Time;
use paseo_workspaces::importing::{
    Abilities, Attempt, Found, Goal, Home, Importing, Page, Project, Provider, Question, Row,
    Scope, Session, SessionKey, Target, describe, is_same,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    scope: Option<Place>,
    projects: Vec<(String, String)>,
    can: Can,
    steps: Vec<Stepped>,
    folders: Folders,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    workspace_id: String,
    cwd: String,
}

#[derive(Deserialize)]
struct Can {
    lists: bool,
    searches: bool,
    fills: bool,
}

#[derive(Deserialize)]
struct Stepped {
    step: Vec<Value>,
    shown: Value,
}

#[derive(Deserialize)]
struct Folders {
    folder: String,
    other: String,
    label: String,
    same: bool,
}

#[derive(Deserialize)]
struct SaidProvider {
    provider: String,
    label: Option<String>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaidSession {
    provider_id: String,
    provider_handle_id: String,
    cwd: String,
    title: Option<String>,
    first_prompt_preview: Option<String>,
    last_prompt_preview: Option<String>,
    last_activity_at: String,
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn session(said: SaidSession) -> Session {
    Session {
        key: SessionKey {
            provider: said.provider_id,
            handle: said.provider_handle_id,
        },
        folder: said.cwd,
        title: said.title,
        first_prompt: said.first_prompt_preview,
        last_prompt: said.last_prompt_preview,
        last_activity: Time::parse(&said.last_activity_at).unwrap(),
    }
}

fn provider(said: SaidProvider) -> Provider {
    Provider {
        id: said.provider,
        label: said.label,
        is_enabled: said.enabled != Some(false),
    }
}

/// What the daemon says to a question. The original finds the problem of the provider in it.
fn found(said: &Value, asked: &Question) -> Found {
    let sessions: Vec<SaidSession> = read(&said["entries"]);
    let problems = said["providerErrors"].as_array().into_iter().flatten();
    let mut own = problems.filter(|one| one["provider"] == *asked.provider);
    Found {
        sessions: sessions.into_iter().map(session).collect(),
        already_imported: said["filteredAlreadyImportedCount"].as_u64().unwrap_or(0),
        problem: own.next().map(|one| read(&one["message"])),
    }
}

/// The app with a daemon that answers when the story says so.
struct Played {
    importing: Importing,
    target: Target,
    projects: Vec<Project>,
    scope: Option<Scope>,
    /// Without an answer yet.
    asked: Vec<(Question, Attempt)>,
    done: Vec<Value>,
}

impl Played {
    fn follow(&mut self) {
        self.importing
            .follow(self.target.clone(), self.projects.clone());
    }

    fn step(&mut self, step: &[Value]) {
        let text = |at: usize| step[at].as_str().unwrap();
        let importing = &mut self.importing;
        match text(0) {
            "open" => importing.open(self.scope.clone().map_or(Goal::Open, Goal::Fill)),
            "close" => importing.close(),
            "providers" => {
                let said: Vec<SaidProvider> = read(&step[2]);
                let all = said.into_iter().map(provider).collect();
                importing.set_providers(read(&step[1]), all);
            }
            "answer" => {
                let at = usize::try_from(step[1].as_u64().unwrap()).unwrap();
                let (question, attempt) = self.asked.remove(at);
                let answer = match &step[2] {
                    Value::Null => Err(read(&step[3])),
                    said => Ok(found(said, &question)),
                };
                importing.answer(&question, attempt, answer);
            }
            "text" if self.target.can.searches => importing.set_text(text(1)),
            "text" => {}
            "pause" => importing.pause(),
            "all" => importing.show_all(),
            "more" => importing.load_more(),
            "refresh" => self.asked.extend(importing.refresh()),
            "retry" => self.asked.extend(importing.retry(text(1))),
            "connection" => {
                self.target.is_connected = read(&step[1]);
                self.follow();
            }
            "choose" => {
                let all = text(1) == "__all__";
                importing.choose_provider((!all).then(|| text(1).into()));
            }
            "import" => {
                let (provider, handle) = text(1).split_once('-').unwrap();
                let key = SessionKey {
                    provider: provider.into(),
                    handle: handle.into(),
                };
                if let Some(wish) = importing.import(&key) {
                    let key = wish.session;
                    let (provider, handle, folder, home) =
                        (key.provider, key.handle, wish.folder, wish.home);
                    let home = match home {
                        Home::Workspace(id) => Some(id),
                        Home::OfFolder => None,
                        Home::New => panic!("nobody asked for a new one"),
                    };
                    let said = json!(["import", provider, handle, folder, home]);
                    self.done.push(said);
                }
            }
            "imported" if step[1] == true => {
                importing.imported();
                importing.close();
            }
            "imported" => importing.fail(),
            other => panic!("{other}"),
        }
        self.asked.extend(self.importing.ask());
        assert_eq!(self.importing.ask(), [], "it asks once");
    }

    fn shown(&mut self) -> Value {
        let Page {
            is_scoped,
            notices,
            problems,
            choices,
            rows,
            is_busy,
            has_more,
            is_refreshing,
            empty,
        } = self.importing.page();
        let name = &self.target.name;
        let choices: Vec<_> = choices
            .into_iter()
            .map(|one| (one.provider, one.label))
            .collect();
        let has_choice = choices.len() > 1;
        let all = [("__all__".to_owned(), "All".to_owned())];
        let choices: Vec<_> = all.into_iter().chain(choices).collect();
        let row = |row: Row| {
            let id = format!("{}-{}", row.key.provider, row.key.handle);
            let time = match row.is_importing {
                true => "Importing...".into(),
                false => row.last_activity.to_string(),
            };
            let mut all = vec![json!(id), json!(is_busy), json!(row.title), json!(time)];
            all.push(json!(row.preview));
            all.extend(row.folder.map(Value::from));
            all
        };
        let problems = problems.into_iter().map(|problem| {
            let mut texts = vec![format!("Could not load {} sessions", problem.label)];
            texts.extend(problem.why);
            json!([problem.provider, texts, problem.is_running])
        });
        let asked = self.asked.iter().map(|(question, _)| {
            json!([
                question.folder,
                question.text,
                question.limit,
                question.provider
            ])
        });
        let chosen = self.importing.provider().unwrap_or("__all__");
        json!({
            "scope": if is_scoped { "This workspace".into() } else { format!("Sessions on {name}") },
            "search": self.target.can.searches,
            "busy": is_refreshing,
            "choices": has_choice.then_some(choices),
            "chosen": has_choice.then_some(chosen),
            "notices": notices.into_iter().map(|notice| notice.text()).collect::<Vec<_>>(),
            "errors": problems.collect::<Vec<_>>(),
            "rows": rows.into_iter().map(row).collect::<Vec<_>>(),
            "more": has_more.then_some(is_refreshing),
            "empty": empty,
            "asked": asked.collect::<Vec<_>>(),
            "done": std::mem::take(&mut self.done),
        })
    }
}

#[test]
fn it_shows_the_same_as_the_original() {
    let stories = match std::env::var("PASEO_IMPORTING") {
        Ok(file) => std::fs::read_to_string(file).unwrap(),
        Err(_) => include_str!("original-importing.jsonl").to_owned(),
    };
    for (number, line) in stories.lines().enumerate() {
        let story: Story = serde_json::from_str(line).unwrap();
        let projects = story.projects.into_iter();
        let projects: Vec<_> = projects
            .map(|(folder, name)| Project { folder, name })
            .collect();
        let Folders {
            folder,
            other,
            label,
            same,
        } = story.folders;
        assert_eq!(
            describe(&folder, &projects),
            label,
            "{number}: {folder:?} {projects:?}"
        );
        assert_eq!(
            is_same(&folder, &other),
            same,
            "{number}: {folder:?} {other:?}"
        );
        let mut played = Played {
            importing: Importing::new(),
            target: Target {
                name: "Host".into(),
                is_connected: true,
                can: Abilities {
                    lists: story.can.lists,
                    searches: story.can.searches,
                    fills_workspaces: story.can.fills,
                },
            },
            projects,
            scope: story.scope.map(|place| Scope {
                workspace: place.workspace_id,
                folder: place.cwd,
            }),
            asked: vec![],
            done: vec![],
        };
        played.follow();
        let mut steps = String::new();
        for (at, Stepped { step, shown }) in story.steps.into_iter().enumerate() {
            steps += &format!("{}\n", json!(step));
            played.step(&step);
            let own = played.shown();
            for (part, wanted) in shown.as_object().unwrap() {
                assert_eq!(
                    &own[part], wanted,
                    "{part} of story {number}, step {at}:\n{steps}"
                );
            }
        }
    }
}
