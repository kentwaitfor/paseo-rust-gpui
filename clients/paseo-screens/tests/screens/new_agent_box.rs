//! What the message box of a new agent offers.

use paseo_attachments_view::names as attached;

use super::new_agents::NEW_AGENT;
use super::*;

impl App {
    /// Opens a tab for a new agent.
    fn with_new_agent() -> (Self, Subject) {
        let mut app = Self::with_provider();
        app.driver.press(NEW_AGENT);
        let draft = app.draft();
        app.asked.take();
        (app, draft)
    }

    fn pick_model(&mut self, model: &str) {
        self.driver.click(&composer::MODEL);
        self.driver.click(&composer::model("mock", model));
        self.driver.wait(Duration::from_millis(16));
    }

    /// The setups of the new agents whose commands it asked for.
    fn setups(&self) -> Vec<Value> {
        let asked = self.asked.asked_commands.take();
        let setups = asked.iter().map(|setup| serde_json::from_str(setup));
        setups.collect::<Result<_, _>>().unwrap()
    }
}

#[test]
fn a_new_agent_offers_the_commands_that_fit_its_setup() {
    let (mut app, _) = App::with_new_agent();
    *app.asked.commands.borrow_mut() = Ok(vec!["fast".into()]);
    app.asked.asked_commands.take();
    app.driver.type_text("/fa");
    // It says that a model has to be chosen first.
    assert!(app.is_there(&composer::COMPLETION));
    assert!(app.setups().is_empty());
    app.pick_model("large");
    assert!(app.is_there(&composer::completion("/fast")));
    let large = json!({ "provider": "mock", "cwd": "/", "modeId": "ask", "model": "large" });
    assert_eq!(app.setups(), [large]);
    app.driver.press("enter");
    assert_eq!(app.written(), "/fast ");

    // They are known now, but for another mode there may be others.
    app.driver.type_text("/");
    app.driver.press("backspace");
    app.driver.type_text("/");
    assert!(app.setups().is_empty());
    app.driver.press("shift-tab");
    let other = json!({ "provider": "mock", "cwd": "/", "modeId": "do", "model": "large" });
    assert_eq!(app.setups(), [other]);
}

#[test]
fn a_new_agent_has_no_commands_of_paseo() {
    let (mut app, draft) = App::with_new_agent();
    app.pick_model("small");
    app.driver.type_text("/exi");
    assert!(!app.is_there(&composer::completion("/exit")));
    app.driver.type_text("t");
    app.asked.take();
    app.driver.press("enter");
    let asked = app.asked.take();
    assert_eq!(
        asked.last().unwrap(),
        "start mock small ask in one /: /exit"
    );
    assert!(app.is_there(&list::tab(&draft)));
}

#[test]
fn a_new_agent_offers_files_and_issues_of_its_folder() {
    let (mut app, draft) = App::with_new_agent();
    app.pick_model("small");
    app.asked.take();
    app.driver.type_text("See @be");
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(app.asked.take(), ["search / for ", "search / for be"]);
    app.driver.press("up enter");
    assert_eq!(app.written(), "See \"docs\"");

    app.comes_from("https://github.com/a/b.git");
    app.driver.type_text(" https://github.com/a/b/issues/7");
    app.driver.wait(Duration::from_millis(310));
    assert_eq!(app.asked.take(), [r#"references in / for "7""#]);
    let Subject::Draft(id) = draft else {
        panic!("{draft:?} is no draft");
    };
    let chip = attached::remove(&format!("composer-{id}"), "issue:7");
    assert!(app.is_there(&chip));
}

#[test]
fn a_profile_fills_in_the_choices_of_a_new_agent() {
    let mut app = App::with_profiles(json!([{
        "id": "own", "name": "Own", "provider": "mock", "model": "small", "modeId": "plan",
        "systemPrompt": "Be quick", "options": { "web": true },
    }]));
    app.driver.press(NEW_AGENT);
    app.pick_profile("own");
    assert_eq!(app.model(), "Select model (small)");
    // The caret is in the box again.
    app.driver.type_text("Go");
    app.asked.take();
    app.driver.press("enter");
    assert_eq!(app.asked.take(), ["start mock small plan in one /: Go"]);
}

#[test]
fn a_dot_tells_that_a_new_agent_has_something_unsent() {
    let (mut app, draft) = App::with_new_agent();
    let dot = list::tab_unsaved(&draft);
    assert!(!app.is_there(&dot));
    let before = app.driver.find(&list::tab(&draft)).unwrap();
    app.driver.type_text("a");
    let (tab, dot_place) = (list::tab(&draft), app.driver.find(&dot).unwrap());
    let after = app.driver.find(&tab).unwrap();
    assert_eq!(after.size.width, before.size.width + px(12.));
    assert_eq!(dot_place.size, size(px(8.), px(8.)));
    app.driver.press("backspace");
    assert!(!app.is_there(&dot));
}
