//! Files in the tabs of a workspace.

use std::task::Waker;

use paseo_client::chat::{Content, Row, Time, ToolCall, ToolStatus};
use paseo_client::files::open::{self, News, Trouble};
use paseo_files_view::names as file;
use paseo_screens::{OpenFile, Reading};
use paseo_ui::question;
use paseo_ui::storage::Storage;

use super::*;

/// The open files, by their paths.
#[derive(Default)]
pub struct Files {
    pub heard: Heard<News>,
    /// What is in each file. The daemon can read no other.
    texts: Rc<RefCell<BTreeMap<String, String>>>,
    /// Where files are, by the ends of their paths.
    pub places: RefCell<BTreeMap<String, String>>,
    /// The paths that lead to folders.
    pub folders: RefCell<BTreeSet<String>>,
    /// Whether nobody hears yet what is a folder.
    pub waits: Rc<Cell<bool>>,
    waker: Rc<RefCell<Option<Waker>>>,
}

impl Files {
    pub fn find(&self, ending: &str) -> Option<String> {
        self.places.borrow().get(ending).cloned()
    }

    pub fn answer_now(&self) {
        self.waits.set(false);
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }

    pub fn list(&self, path: &str) -> Answer<Folder> {
        let is_there = self.folders.borrow().contains(path);
        let (waits, waker) = (self.waits.clone(), self.waker.clone());
        Box::pin(async move {
            poll_fn(|cx| match waits.get() {
                true => {
                    *waker.borrow_mut() = Some(cx.waker().clone());
                    Poll::Pending
                }
                false => Poll::Ready(()),
            })
            .await;
            is_there
                .then(|| from(json!({ "path": "", "entries": [] })))
                .ok_or_else(|| Failure::TimedOut("No such folder".into()))
        })
    }

    pub fn open(
        &self,
        asked: ReadFile,
        notes: Rc<RefCell<Vec<String>>>,
        hear: Hear<News>,
        cx: &mut gpui::App,
    ) -> Rc<dyn OpenFile> {
        Rc::new(Opened {
            texts: self.texts.clone(),
            notes,
            _listening: listen(&self.heard, asked.path.clone(), hear, cx),
            path: asked.path,
        })
    }
}

struct Opened {
    path: String,
    texts: Rc<RefCell<BTreeMap<String, String>>>,
    notes: Rc<RefCell<Vec<String>>>,
    _listening: Task<()>,
}

impl OpenFile for Opened {
    fn look(&self, looks: bool) {
        let what = if looks { "look at" } else { "leave" };
        self.notes
            .borrow_mut()
            .push(format!("{what} {}", self.path));
    }

    fn retry(&self) {
        self.notes.borrow_mut().push(format!("retry {}", self.path));
    }

    fn read(&self, _: &mut gpui::App) -> Task<Result<FileRead, String>> {
        self.notes.borrow_mut().push(format!("read {}", self.path));
        let texts = self.texts.borrow();
        let text = texts
            .get(&self.path)
            .ok_or_else(|| "It can't be read".to_owned());
        Task::ready(text.map(|text| FileRead {
            about: about(&self.path, text),
            bytes: text.as_bytes().into(),
        }))
    }

    /// As if somebody else had changed a file whose text is "theirs".
    fn write(
        &self,
        text: &str,
        force: bool,
        _: &mut gpui::App,
    ) -> Task<Result<open::Version, Trouble>> {
        let over = if force { " over all" } else { "" };
        let note = format!("write {text:?} to {}{over}", self.path);
        self.notes.borrow_mut().push(note);
        let mut texts = self.texts.borrow_mut();
        if !force && texts.get(&self.path).is_some_and(|text| text == "theirs") {
            return Task::ready(Err(Trouble::Changed));
        }
        texts.insert(self.path.clone(), text.into());
        Task::ready(Ok(open::Version {
            size: text.len() as u64,
            modified_at: TIME.into(),
            revision: Some(text.into()),
        }))
    }
}

fn about(path: &str, text: &str) -> AboutFile {
    AboutFile {
        path: path.into(),
        kind: FileKind::Text,
        mime: "text/plain".into(),
        size: text.len() as u64,
        modified_at: TIME.into(),
        revision: Some(text.into()),
    }
}

impl App {
    /// As [`App::tell_while`], with the workspaces in a folder of their own.
    pub fn tell_files(&mut self, agents: Vec<Agent>, is_connected: bool) {
        self.follow(Told {
            directory: directory_in("/repo", agents.clone(), &["one", "two"]),
            ..Self::told(agents, is_connected)
        });
    }

    pub fn load_rows(&mut self, agent: &str, rows: Vec<Row>) {
        let mut open = OpenChat::default();
        open.is_synced = true;
        open.chat.rows.settled = rows.into_iter().map(Arc::new).collect();
        self.follow_open(agent, Status::Ready, open);
    }

    /// What becomes of an open file.
    fn tell_file(&mut self, path: &str, news: News) {
        let files = self.asked.files.heard.clone();
        self.driver.update(|_, cx| tell(&files, path, news, cx));
    }

    /// The daemon finds an open file with this in it.
    pub fn find_file(&mut self, path: &str, text: &str) {
        let texts = &self.asked.files.texts;
        texts.borrow_mut().insert(path.into(), text.into());
        self.tell_file(path, News::Shown(open::Shown::Ready(about(path, text))));
        self.driver.wait(Duration::from_millis(200));
    }

    pub fn label(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }
}

pub fn file_tab(path: &str) -> Name {
    list::tab(&Subject::File(path.into()))
}

/// What is kept when workspace "one" has these files in tabs.
pub fn with_kept_files(files: &[Value]) -> Rc<Memory> {
    let tab = |file: &Value| {
        let mut target = file.clone();
        target["kind"] = "file".into();
        json!({ "tabId": file["path"], "target": target, "createdAt": 0 })
    };
    let main = json!({ "id": "main", "tabs": files.iter().map(tab).collect::<Vec<_>>() });
    let layout = json!({ "root": { "kind": "pane", "pane": main }, "focusedPaneId": "main" });
    let state = json!({ "layoutByWorkspace": { "host:one": layout } });
    let kept = Rc::new(Memory::default());
    let text = json!({ "state": state, "version": 2 }).to_string();
    kept.write("workspace-layout-state", &text);
    kept
}

/// Workspace "one" with an agent, and with these files in tabs from the last time.
pub fn with_files(files: &[Value]) -> App {
    let kept = with_kept_files(files);
    let mut app = App::open_again(WIDE, &kept);
    app.tell_files(vec![agent("a", "one", &json!({}))], true);
    app.driver.click(&row("one"));
    app
}

pub fn of_files(app: &App) -> Vec<String> {
    let mut told = app.asked.take();
    told.retain(|told| !told.starts_with("view") && !told.starts_with("keep"));
    told
}

#[test]
fn a_file_is_shown_in_its_tab() {
    let mut app = with_files(&[json!({ "path": "src/a.rs" }), json!({ "path": "/etc/b" })]);
    // The one that was opened last. It is outside of the workspace.
    assert_eq!(of_files(&app), ["open /etc/b in /", "look at /etc/b"]);
    assert!(app.is_there(&file::FILE_LOADING));
    app.find_file("/etc/b", "one\ntwo");
    assert_eq!(of_files(&app), ["read /etc/b"]);
    assert_eq!(app.label(&file::FILE_LINES).as_deref(), Some("2 lines"));

    // Somebody else writes it.
    let texts = app.asked.files.texts.clone();
    texts.borrow_mut().insert("/etc/b".into(), "one".into());
    app.tell_file("/etc/b", News::Changed);
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(app.label(&file::FILE_LINES).as_deref(), Some("1 lines"));
    // What there was to see of it stays.
    app.tell_file("/etc/b", News::Deleted);
    assert!(app.is_there(&file::EDITOR));
    app.asked.take();

    app.driver.click(&file_tab("src/a.rs"));
    let told = of_files(&app);
    assert_eq!(
        told,
        ["open src/a.rs in /repo", "leave /etc/b", "look at src/a.rs"]
    );
    app.tell_file("src/a.rs", News::Shown(open::Shown::Missing));
    assert_eq!(
        app.label(&file::FILE_MESSAGE).as_deref(),
        Some("File not found")
    );
    app.driver.click(&file::FILE_RETRY);
    assert_eq!(of_files(&app), ["retry src/a.rs"]);
    app.tell_files(vec![agent("a", "one", &json!({}))], false);
    assert_eq!(
        app.label(&file::FILE_MESSAGE).as_deref(),
        Some("Host disconnected")
    );
}

#[test]
fn the_tab_of_a_file_closes_without_a_question() {
    let mut app = with_files(&[json!({ "path": "a.rs" }), json!({ "path": "b.rs" })]);
    let cross = list::close_tab(&Subject::File("b.rs".into()));
    app.driver.hover(&file_tab("b.rs"));
    app.driver.click(&cross);
    assert!(!app.is_there(&file_tab("b.rs")));
    let open: Vec<_> = app.asked.files.heard.borrow().keys().cloned().collect();
    assert!(open.is_empty(), "{open:?}, but the chat is to the right");
}

#[test]
fn the_paths_of_a_file_can_be_copied() {
    let mut app = with_files(&[json!({ "path": "src/a.rs" }), json!({ "path": "~/b" })]);
    let mut copy = |path: &str, item: &str| {
        let own = Subject::File(path.into());
        let item = list::tab_menu_item(&own, item);
        app.driver.right_click(&list::tab(&own));
        if !app.is_there(&item) {
            app.driver.press("escape");
            return None;
        }
        app.driver.click(&item);
        app.driver.update(|_, cx| cx.read_from_clipboard()?.text())
    };
    let copied = copy("src/a.rs", "copy-path");
    assert_eq!(copied.as_deref(), Some("/repo/src/a.rs"));
    let copied = copy("src/a.rs", "copy-relative-path");
    assert_eq!(copied.as_deref(), Some("src/a.rs"));
    assert_eq!(copy("~/b", "copy-path").as_deref(), Some("~/b"));
    assert_eq!(copy("~/b", "copy-relative-path"), None);
}

#[test]
fn a_file_opens_at_its_line() {
    let kept = json!({ "path": "a.rs", "lineStart": 70 });
    let mut app = with_files(&[kept]);
    app.find_file("a.rs", &"x\n".repeat(99));
    let cursor = app.label(&file::FILE_CURSOR);
    assert_eq!(cursor.as_deref(), Some("Line 70, column 1"));
}

#[test]
fn a_chat_and_a_text_lead_to_files() {
    let mut app = App::open(WIDE);
    let own = agent("a", "one", &json!({ "cwd": "/repo" }));
    app.tell_files(vec![own], true);
    app.driver.click(&row("one"));
    let detail = json!({ "type": "read", "filePath": "/repo/docs/a.md", "content": "x" });
    let call = ToolCall {
        provider: "mock".into(),
        call_id: "call".into(),
        name: "Read".into(),
        mcp: None,
        status: ToolStatus::Completed,
        detail: from(detail),
        metadata: None,
        agent_message: None,
    };
    let call = Row {
        id: "call".into(),
        position: None,
        turn: None,
        time: Time(0),
        metrics: vec![],
        content: Content::ToolCall(Box::new(call)),
    };
    app.load_rows("a", vec![call]);
    app.driver.wait(Duration::from_millis(200));
    let own = chat::call("call");
    app.driver.hover(&chat::toggle(&own));
    app.driver.wait(Duration::from_millis(200));
    app.asked.take();
    app.driver.click(&chat::open_file(&own));
    assert_eq!(
        of_files(&app),
        [
            "list docs/a.md in /repo",
            "open docs/a.md in /repo",
            "look at docs/a.md"
        ]
    );
    app.find_file("docs/a.md", "[there](b.rs#L2)\n\n![c](c.svg)");
    assert_eq!(
        of_files(&app),
        ["read docs/a.md", "read /repo/docs/c.svg in /repo"]
    );
    let page = app.driver.find(&file::MARKDOWN).expect("the page");
    app.driver.click_at(page.origin + point(px(12.), px(12.)));
    assert_eq!(
        of_files(&app),
        [
            "open docs/b.rs in /repo",
            "leave docs/a.md",
            "look at docs/b.rs"
        ]
    );
}

/// A file of a workspace with its caret at the end.
fn with_editor(text: &str) -> App {
    let mut app = with_files(&[json!({ "path": "b.txt" }), json!({ "path": "a.txt" })]);
    app.find_file("a.txt", text);
    app.driver.click(&file::EDITOR);
    app.driver.press("secondary-down");
    app.asked.take();
    app
}

#[test]
fn what_is_typed_in_a_file_is_saved() {
    let mut app = with_editor("one");
    let dot = list::tab_unsaved(&Subject::File("a.txt".into()));
    assert!(!app.is_there(&dot));
    app.driver.type_text(" two");
    assert!(app.is_there(&dot));
    assert_eq!(
        app.label(&file::FILE_STATUS).as_deref(),
        Some("Unsaved changes")
    );
    app.driver.wait(Duration::from_secs(2));
    assert_eq!(of_files(&app), ["write \"one two\" to a.txt"]);
    assert!(!app.is_there(&dot));

    // Somebody else was faster.
    let texts = app.asked.files.texts.clone();
    texts.borrow_mut().insert("a.txt".into(), "theirs".into());
    app.driver.type_text("!");
    app.driver.wait(Duration::from_secs(2));
    assert!(app.is_there(&file::FILE_CONFLICT));
    assert!(app.is_there(&dot));
    assert_eq!(of_files(&app), ["write \"one two!\" to a.txt"]);
}

#[test]
fn a_file_with_changes_closes_only_after_a_question() {
    let mut app = with_editor("one");
    let own = Subject::File("a.txt".into());
    let close = |app: &mut App| {
        app.driver.hover(&list::tab(&own));
        app.driver.click(&list::close_tab(&own));
        app.driver.wait(Duration::from_secs(5));
    };
    app.driver.type_text(" two");
    close(&mut app);
    let asked = app.label(&question::QUESTION).unwrap();
    assert!(asked.contains("Unsaved changes"), "{asked}");
    assert!(of_files(&app).is_empty(), "nothing is saved meanwhile");
    app.driver.click(&NO);
    app.driver.wait(Duration::from_secs(2));
    assert!(app.is_there(&file_tab("a.txt")));
    assert_eq!(of_files(&app), ["write \"one two\" to a.txt"]);

    app.driver.click(&file::EDITOR);
    app.driver.press("secondary-down");
    app.driver.type_text(" three");
    close(&mut app);
    app.driver.click(&YES);
    app.driver.wait(Duration::from_secs(5));
    assert!(!app.is_there(&file_tab("a.txt")));
    let told = of_files(&app);
    assert!(
        !told.iter().any(|told| told.starts_with("write")),
        "{told:?}"
    );
}

#[test]
fn a_text_is_found_in_a_file() {
    let mut app = with_editor("one two one");
    super::find::find(&mut app);
    app.driver.type_text("one");
    app.driver.wait(Duration::from_millis(200));
    let found = app.driver.heard(&Names::found(&file::FILE_FIND));
    let found = found.and_then(|found| found.value);
    assert!(
        found
            .as_deref()
            .is_some_and(|found| found.ends_with("of 2")),
        "{found:?}"
    );
}

#[test]
fn an_open_file_follows_the_choice_of_vims_keys() {
    let mut app = with_editor("one");
    assert!(!app.is_there(&file::FILE_VIM_MODE));
    let reading = Reading {
        has_vim_keys: true,
        ..Reading::default()
    };
    app.driver.update(|_, cx| reading.set(cx));
    app.driver.wait(Duration::from_millis(200));
    assert!(app.is_there(&file::FILE_VIM_MODE));
}
