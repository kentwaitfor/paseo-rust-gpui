//! Tabs whose agent starts with the first message.

use super::*;

impl App {
    /// With an agent in the open workspace, and a provider for others.
    pub(crate) fn with_provider() -> Self {
        Self::with_provider_again(&Rc::new(Memory::default()))
    }

    fn with_provider_again(kept: &Rc<Memory>) -> Self {
        let mut app = Self::open_again(WIDE, kept);
        app.tell(vec![agent("a", "one", &json!({}))]);
        app.driver.click(&row("one"));
        app.provide();
        app.asked.take();
        app
    }

    pub(crate) fn provide(&mut self) {
        self.provide_in("/");
    }

    pub(crate) fn provide_in(&mut self, folder: &str) {
        self.provide_as("ready", folder);
    }

    pub(crate) fn provide_as(&mut self, status: &str, folder: &str) {
        let model = |id: &str| json!({ "provider": "mock", "id": id, "label": id });
        let modes = json!([{ "id": "ask", "label": "Ask" }, { "id": "do", "label": "Do" }]);
        let provider = from(json!({
            "provider": "mock", "status": status, "defaultModeId": "ask", "modes": modes,
            "models": [model("small"), model("large")],
        }));
        let screens = self.screens.clone();
        let folder = OnHost::new(self.host.clone(), FolderId::new(folder));
        self.driver.update(|window, cx| {
            let all = vec![provider].into();
            screens.update(cx, |own, cx| own.follow_providers(folder, all, window, cx));
        });
    }

    /// The only tab for an agent that is not there yet.
    pub(crate) fn draft(&mut self) -> Subject {
        let kept = self
            .driver
            .update(|_, cx| storage(cx).read(Layouts::NAME))
            .expect("the tabs are kept");
        let (_, id) = kept.split_once(r#""draftId":""#).expect("a draft");
        Subject::Draft(id.split('"').next().expect("its name").into())
    }

    pub(crate) fn finish(&mut self, result: Result<String, Failure>) {
        let before = self.asked.started.replace(Some(Started::Done(result)));
        let Some(Started::Waits(waker)) = before else {
            panic!("no agent is starting");
        };
        waker.wake();
        self.driver.wait(Duration::ZERO);
    }

    fn title(&mut self, tab: &Subject) -> String {
        let heard = self.driver.heard(&list::tab(tab)).expect("a tab");
        heard.label.unwrap_or_default()
    }
}

/// In the chat, before and after the agent is there.
fn first_prompt(draft: &Subject) -> Name {
    let Subject::Draft(id) = draft else {
        panic!("{draft:?} has no agent yet");
    };
    chat::prompt(&format!("{id}:initial-message"))
}

pub(crate) const NEW_AGENT: &str = if cfg!(target_os = "macos") {
    "cmd-shift-a"
} else {
    "ctrl-shift-a"
};

#[test]
fn the_first_message_starts_an_agent_in_the_same_tab() {
    let mut app = App::with_provider();
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::NEW_AGENT);
    let draft = app.draft();
    assert_eq!(app.title(&draft), "New Agent");
    assert!(app.driver.has_focus(&composer::TEXT));
    assert_eq!(app.asked.take(), ["view nothing"]);

    app.driver.type_text("Hello");
    app.driver.press("enter");
    assert_eq!(app.written(), "Hello", "no model is chosen");
    assert!(app.is_there(&composer::ERROR));
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "large"));
    app.driver.wait(Duration::from_millis(16));
    assert_eq!(app.asked.take(), ["options of mock"]);
    app.driver.click(&composer::TEXT);
    app.driver.press("shift-tab");
    app.driver.press("enter");
    let started = "start mock large do in one /: Hello";
    assert_eq!(app.asked.take(), ["options of mock", started]);

    // The chat shows the message already, and the box takes nothing more.
    assert_eq!(app.title(&draft), "Hello");
    assert!(app.is_there(&first_prompt(&draft)));
    assert!(!app.is_there(&composer::ERROR));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("More");
    assert_eq!(app.written(), "");

    // The daemon tells of the agent before it answers.
    let none = json!({});
    app.tell(vec![agent("a", "one", &none), agent("new", "one", &none)]);
    assert!(!app.is_there(&agent_tab("new")));
    app.finish(Ok("new".into()));
    assert!(app.is_there(&agent_tab("new")));
    assert!(!app.is_there(&list::tab(&draft)));
    assert!(app.is_there(&first_prompt(&draft)), "the chat goes on");
    assert_eq!(app.asked.take(), ["view new", "keep a new"]);
    app.load("new", Status::Ready, true);
    assert!(app.driver.has_focus(&composer::TEXT));
    app.driver.type_text("More");
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["send new: More"]);
}

#[test]
fn a_message_comes_back_if_no_agent_started() {
    let mut app = App::with_provider();
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "small"));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Hello");
    app.driver.press("enter");
    app.finish(Err(Failure::TimedOut("It took too long".into())));
    assert_eq!(app.written(), "Hello");
    assert_eq!(app.title(&draft), "New Agent");
    assert!(app.is_there(&composer::ERROR));
    assert!(!app.is_there(&first_prompt(&draft)));
    app.asked.take();
    app.driver.press("enter");
    let started = "start mock small ask in one /: Hello";
    assert_eq!(app.asked.take(), [started], "it has the caret again");
}

#[test]
fn an_unfinished_new_agent_is_there_again_after_a_restart() {
    let kept = Rc::new(Memory::default());
    let mut app = App::with_provider_again(&kept);
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "large"));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Unfinished");
    app.driver.wait(Duration::from_secs(1));

    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.provide();
    assert!(app.is_there(&list::tab(&draft)));
    assert_eq!(app.written(), "Unfinished");
    assert_eq!(app.model(), "Select model (large)");

    // The user would lose it.
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    app.driver.click(&NO);
    assert!(app.is_there(&list::tab(&draft)));
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    app.driver.click(&YES);
    assert!(!app.is_there(&list::tab(&draft)));
    app.driver.wait(Duration::from_secs(1));
    let drafts = app.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
    assert!(!drafts.expect("they are kept").contains("Unfinished"));
}

#[test]
fn an_empty_new_agent_closes_at_once() {
    let mut app = App::with_provider();
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.right_click(&list::tab(&draft));
    app.driver.click(&list::tab_menu_item(&draft, "close"));
    assert!(!app.is_there(&YES));
    assert!(!app.is_there(&list::tab(&draft)));
    assert!(app.is_there(&agent_tab("a")));
}

#[test]
fn an_agent_whose_draft_closed_gets_a_tab_of_its_own() {
    let mut app = App::with_provider();
    app.driver.press(NEW_AGENT);
    let draft = app.draft();
    app.driver.click(&composer::MODEL);
    app.driver.click(&composer::model("mock", "small"));
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Hello");
    app.driver.press("enter");
    app.driver.hover(&list::tab(&draft));
    app.driver.click(&list::close_tab(&draft));
    assert!(!app.is_there(&YES), "the message is on its way");
    app.finish(Ok("new".into()));
    assert!(!app.is_there(&agent_tab("new")));
    let none = json!({});
    app.tell(vec![agent("a", "one", &none), agent("new", "one", &none)]);
    assert!(app.is_there(&agent_tab("new")));
}
