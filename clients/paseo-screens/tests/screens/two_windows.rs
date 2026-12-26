//! Several windows of the app, and several tabs of a browser, keep things in the same place.

use paseo_ui::storage::Storage as _;

use super::*;

/// What another tab of the browser wrote to agent "b" a moment ago.
fn write_elsewhere(app: &mut App, text: &str) {
    app.driver.update(|_, cx| {
        let storage = storage(cx);
        let kept = storage.read("paseo-drafts");
        let mut kept: Value = kept.map_or_else(
            || json!({ "version": 5, "state": { "drafts": {}, "createModalDraft": null } }),
            |kept| serde_json::from_str(&kept).expect("JSON"),
        );
        let now = u64::try_from(jiff::Timestamp::now().as_millisecond()).expect("after 1970");
        kept["state"]["drafts"]["agent:host:b"] = json!({
            "input": { "text": text, "attachments": [] },
            "lifecycle": "active", "updatedAt": now, "version": 1,
        });
        storage.write("paseo-drafts", &kept.to_string());
    });
}

#[test]
fn what_is_written_in_another_tab_of_the_browser_stays() {
    let mut app = App::open_chat(Turn::default());
    write_elsewhere(&mut app, "From there");
    app.driver.type_text("From here");
    app.driver.wait(Duration::from_secs(1));
    let kept = app.driver.update(|_, cx| storage(cx).read("paseo-drafts"));
    let kept: Value = serde_json::from_str(&kept.expect("it is kept")).expect("JSON");
    let text = |agent: &str| kept["state"]["drafts"][agent]["input"]["text"].clone();
    assert_eq!(text("agent:host:a"), "From here");
    assert_eq!(text("agent:host:b"), "From there");
}

#[test]
fn a_box_opens_with_what_another_tab_of_the_browser_has() {
    let mut app = App::open_chat(Turn::default());
    write_elsewhere(&mut app, "From there");
    app.driver.click(&agent_tab("b"));
    app.load("b", Status::Ready, true);
    assert_eq!(app.written(), "From there");
}

impl App {
    /// One more window, with a connection of its own to the same daemon.
    fn beside(&self) -> Self {
        let mut app = Self::open_with(|view| self.driver.open_beside(WIDE, view));
        app.tell(vec![
            agent("a", "one", &json!({})),
            agent("b", "one", &json!({})),
            agent("c", "two", &json!({})),
        ]);
        app
    }

    fn open_agent(&mut self, id: &str, workspace: &str) {
        self.driver.click(&row(workspace));
        self.driver.click(&agent_tab(id));
        self.load(id, Status::Ready, true);
    }

    fn kept(&mut self, name: &str) -> String {
        let kept = self.driver.update(|_, cx| storage(cx).read(name));
        kept.expect("it is kept")
    }
}

/// Two windows with the chat of the same agent.
fn both() -> (App, App) {
    let one = App::open_chat(Turn::default());
    let mut two = one.beside();
    two.open_agent("a", "one");
    (one, two)
}

#[test]
fn a_message_is_there_in_every_window() {
    let (mut one, mut two) = both();
    two.driver.type_text("From two");
    assert_eq!(one.written(), "", "not with every key");
    two.driver.wait(Duration::from_secs(1));
    assert_eq!(one.written(), "From two");

    // What came from the other window is no news.
    two.driver.type_text(" and more");
    two.driver.wait(Duration::from_secs(1));
    assert_eq!(two.written(), "From two and more");
    assert_eq!(one.written(), "From two and more");

    two.driver.press("enter");
    two.driver.wait(Duration::from_secs(1));
    assert_eq!(
        two.asked.take().last().unwrap(),
        "send a: From two and more"
    );
    assert_eq!(one.written(), "", "it was sent");
    assert!(
        !one.asked
            .take()
            .iter()
            .any(|asked| asked.starts_with("send"))
    );
}

#[test]
fn a_window_leaves_the_pictures_of_the_others() {
    let files = Files::new("two-windows", &["b.png"]);
    let kept = Rc::new(Memory::default());
    let mut one = App::open_again(WIDE, &kept);
    let mut two = one.beside();
    one.tell(vec![agent("a", "one", &json!({}))]);
    one.open_agent("a", "one");
    one.driver.click(&composer::ATTACH);
    one.driver.click(&composer::ADD_PICTURE);
    one.driver.choose_files(files.paths(&["b.png"]));
    one.driver.wait(Duration::from_secs(1));

    // A picture that goes takes away those that nobody has.
    two.open_agent("c", "two");
    two.driver.click(&composer::ATTACH);
    two.driver.click(&composer::ADD_PICTURE);
    two.driver.choose_files(files.paths(&["b.png"]));
    two.driver.wait(Duration::from_secs(1));
    two.driver.click(&composer::SEND);
    two.driver.wait(Duration::from_secs(1));
    // So does a window that opens.
    let _three = one.beside();

    let mut again = App::open_again(WIDE, &kept);
    again.tell(vec![agent("a", "one", &json!({}))]);
    again.open_agent("a", "one");
    assert!(again.is_there(&composer::TRAY));
}

#[test]
fn a_window_that_closes_keeps_what_was_just_written() {
    let kept = Rc::new(Memory::default());
    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.open_agent("a", "one");
    app.driver.type_text("Just now");
    let App {
        mut driver,
        screens,
        asked,
        ..
    } = app;
    drop((screens, asked));
    driver.update(|window, _| window.remove_window());
    let drafts = kept.read("paseo-drafts").expect("they are kept");
    assert!(drafts.contains("Just now"));
}

#[test]
fn the_tabs_of_every_window_are_kept() {
    let (mut one, mut two) = both();
    one.driver.click(&agent_tab("b"));
    two.driver.click(&row("two"));
    let selected = |app: &mut App, workspace: &str| -> Value {
        let kept: Value = serde_json::from_str(&app.kept("workspace-layout-state")).expect("JSON");
        let layout = &kept["state"]["layoutByWorkspace"][format!("host:{workspace}")];
        layout["root"]["group"]["children"][0]["pane"]["focusedTabId"].clone()
    };
    assert_eq!(selected(&mut one, "one"), "agent_b");
    assert_eq!(selected(&mut one, "two"), "agent_c");

    // The second window did nothing in the first workspace since then, so it says nothing of it.
    two.tell(vec![
        agent("a", "one", &json!({})),
        agent("b", "one", &json!({})),
        agent("c", "two", &json!({})),
    ]);
    assert_eq!(selected(&mut two, "one"), "agent_b");
    // Another window that opens the workspace starts with that.
    let mut three = two.beside();
    three.driver.click(&row("one"));
    assert_eq!(selected(&mut three, "one"), "agent_b");
}

#[test]
fn the_workspace_that_was_opened_last_in_any_window_counts() {
    let (mut one, mut two) = both();
    two.driver.click(&row("two"));
    // It is open there already.
    one.driver.click(&row("one"));
    let last = |app: &mut App| -> Value {
        let kept = app.kept("paseo:last-workspace-route-selection");
        serde_json::from_str::<Value>(&kept).expect("JSON")["workspaceId"].clone()
    };
    assert_eq!(last(&mut one), "two");
    two.driver.click(&row("one"));
    assert_eq!(last(&mut one), "one");
}
