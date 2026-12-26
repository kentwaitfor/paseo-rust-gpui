//! Elements that somebody chooses on a page, with a stand-in for the program that has the page.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::ClipboardEntry;
use paseo_attachments::{Element, Part};
use paseo_attachments_view::names as attached;
use paseo_browser_link::{PageAsk, PageTell, ScriptId};
use paseo_browser_view::names as browser;
use paseo_client::chats::Status;
use paseo_shortcuts::Action;
use paseo_ui::names::Name;
use paseo_ui::toast::TOAST;
use paseo_workspaces::{Launch, WorkspaceKey};
use serde_json::json;

use super::browsing::{Program, browsing};
use super::{App, agent_tab, host};

const PAGE: &str = "http://localhost:3000/";

impl App {
    /// The person presses the button and then chooses an element.
    fn picks(&mut self, program: &Program, button: &Name, png: Option<&str>) {
        program.asks();
        self.driver.click(button);
        let id = program.asks().into_iter().find_map(|ask| match ask {
            PageAsk::Run { id, script } if script == paseo_browser::PICK => Some(id),
            _ => None,
        });
        let element = json!({ "state": "chosen", "element": {
            "url": PAGE, "selector": "#save", "tag": "button", "text": "Save",
            "outerHTML": format!("<button>{}</button>", "a".repeat(2500)),
            "computedStyles": [["display", "flex"]], "scrolled": { "x": 0, "y": 0 },
            "boundingRect": { "x": 10, "y": 20, "width": 80, "height": 30 },
            "reactSource": { "fileName": "a.tsx", "lineNumber": 3, "columnNumber": 7, "componentName": "Save" },
            "parentChain": ["form"], "children": ["b"],
        } });
        let id = id.expect("the page is asked");
        let result = Ok(element);
        self.page_tells(program, 1, PageTell::Result { id, result });
        let id = program.asks().into_iter().find_map(|ask| match ask {
            PageAsk::Capture { id, .. } => Some(id),
            _ => None,
        });
        let (id, png) = (id.expect("a picture"), png.map(str::to_owned));
        self.page_tells(program, 1, PageTell::Captured { id, png });
    }

    fn elements(&mut self) -> Vec<Element> {
        let screens = self.screens.clone();
        let key = WorkspaceKey {
            host: host(),
            id: "one".into(),
        };
        self.driver
            .update(|_, cx| screens.read(cx).elements_of(&key).cloned().collect())
    }

    fn toast_says(&mut self) -> String {
        let toast = self.driver.heard(&TOAST).and_then(|toast| toast.label);
        toast.unwrap_or_default()
    }

    /// What it has as texts, and how many pictures.
    fn clipboard(&mut self) -> (Option<String>, usize) {
        let item = self.driver.update(|_, cx| cx.read_from_clipboard());
        let item = item.expect("something was copied");
        let is_picture = |entry: &&ClipboardEntry| matches!(entry, ClipboardEntry::Image(_));
        (
            item.text(),
            item.entries().iter().filter(is_picture).count(),
        )
    }
}

/// With a page in a tab beside that of "a".
fn open() -> (App, Program) {
    let (mut app, program) = browsing(&Rc::default());
    app.load("a", Status::Ready, true);
    app.act(Action::NewTab);
    app.driver
        .click(&paseo_new_tab_view::names::launch(Launch::Browser));
    app.driver.wait(Duration::from_millis(100));
    let address = PAGE.into();
    app.page_tells(&program, 1, PageTell::Address { address });
    app.page_loads(&program, false);
    (app, program)
}

/// The numbers that the page was asked to draw last.
fn numbers(program: &Program) -> Option<String> {
    let scripts = program.asks().into_iter().filter_map(|ask| match ask {
        PageAsk::Run { script, .. } => Some(script),
        _ => None,
    });
    let script = scripts.last()?;
    let from = script.rfind("([").map_or(0, |from| from + 1);
    Some(script[from..].to_owned())
}

impl App {
    fn page_loads(&mut self, program: &Program, loading: bool) {
        let tell = PageTell::Loading {
            loading,
            back: false,
            forward: false,
        };
        self.page_tells(program, 1, tell);
    }
}

#[test]
fn an_element_with_a_comment_goes_to_the_message_box_and_gets_a_number() {
    let (mut app, program) = open();
    app.picks(&program, &browser::PICK, Some("AQI="));
    app.driver.type_text("  Bigger ");
    app.driver.press("ctrl-enter");
    app.driver.wait(Duration::from_millis(100));
    let picked = app.elements();
    let [element] = &picked[..] else {
        panic!("{picked:?}");
    };
    assert_eq!(element.comment.as_deref(), Some("Bigger"));
    assert_eq!(element.picture, Some(Arc::from([1, 2])));
    assert_eq!(element.html.len(), Element::MOST_HTML + 3);
    let told = element.for_agent();
    assert!(told.contains("source: Save @ a.tsx:3:7\n"), "{told}");
    assert!(told.contains("feedback: Bigger\n"), "{told}");
    let first = r##"[{"index":1,"selector":"#save"}])"##;
    assert_eq!(numbers(&program).as_deref(), Some(first));

    app.picks(&program, &browser::PICK, None);
    app.driver.click(&browser::ATTACH);
    app.driver.wait(Duration::from_millis(100));
    let second = app.elements().pop().expect("another one");
    assert_eq!((&second.comment, &second.picture), (&None, &None));
    let both = r##"[{"index":1,"selector":"#save"},{"index":2,"selector":"#save"}])"##;
    assert_eq!(numbers(&program).as_deref(), Some(both));
    app.driver.click(&agent_tab("a"));
    app.driver.wait(Duration::from_millis(400));
    let remove = |element: Element| attached::remove("composer-a", &Part::element(element).key);
    app.driver.click(&remove(element.clone()));
    app.driver.wait(Duration::from_millis(100));
    assert_eq!(app.elements(), [second]);
    assert_eq!(numbers(&program).as_deref(), Some(first));
}

#[test]
fn an_element_is_copied_with_its_picture() {
    let (mut app, program) = open();
    app.picks(&program, &browser::PICTURE, None);
    assert_eq!(app.toast_says(), "Copied element to clipboard");
    let (text, pictures) = app.clipboard();
    let text = text.unwrap();
    assert!(text.starts_with("<browser-element url=\"http://localhost:3000/\">"));
    assert!(!text.contains("feedback"));
    assert_eq!(pictures, 0);
    app.picks(&program, &browser::PICTURE, Some("AQI="));
    assert_eq!(app.toast_says(), "Copied screenshot to clipboard");
    // GPUI gives a Mac only one of the two.
    let text = (!cfg!(target_os = "macos")).then_some(text);
    assert_eq!(app.clipboard(), (text, 1));
    assert!(app.elements().is_empty());
}

#[test]
fn nobody_can_choose_before_the_page_is_there() {
    let (mut app, program) = open();
    app.page_loads(&program, true);
    app.driver.click(&browser::PICK);
    assert_eq!(app.toast_says(), "Wait for the page to finish loading");
    app.page_loads(&program, false);
    app.driver.click(&browser::PICK);
    let failed = PageTell::Result {
        id: ScriptId(1),
        result: Ok(json!({ "state": "failed" })),
    };
    app.page_tells(&program, 1, failed);
    assert_eq!(app.toast_says(), "Couldn't start element selector");
}
