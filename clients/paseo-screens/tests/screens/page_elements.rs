//! Elements of web pages that go with the next message.

use std::sync::Arc;
use std::time::Duration;

use paseo_attachments::{Element, Part};
use paseo_attachments_view::names as attached;
use paseo_client::directory::Turn;
use paseo_composer_view::names as composer;
use paseo_ui::names::Name;
use paseo_workspaces::WorkspaceKey;

use super::{App, host};

fn button() -> Element {
    Element {
        tag: "button".into(),
        picture: Some(Arc::from([1])),
        ..Element::default()
    }
}

fn link() -> Element {
    Element {
        tag: "a".into(),
        ..Element::default()
    }
}

fn remove(element: Element) -> Name {
    attached::remove("composer-a", &Part::element(element).key)
}

impl App {
    fn choose_element(&mut self, element: Element) {
        let (screens, key) = (self.screens.clone(), open());
        self.driver.update(|_, cx| {
            screens.update(cx, |screens, cx| screens.attach_element(&key, element, cx));
        });
        self.driver.wait(Duration::from_millis(100));
    }

    fn chosen_elements(&mut self) -> Vec<String> {
        let screens = self.screens.clone();
        self.driver.update(|_, cx| {
            let elements = screens.read(cx).elements_of(&open());
            elements.map(|own| own.tag.clone()).collect()
        })
    }
}

fn open() -> WorkspaceKey {
    WorkspaceKey {
        host: host(),
        id: "one".into(),
    }
}

#[test]
fn an_element_of_a_page_goes_with_the_next_message() {
    let mut app = App::open_chat(Turn::default());
    app.choose_element(button());
    app.choose_element(link());
    assert_eq!(app.chosen_elements(), ["button", "a"]);
    app.driver.click(&remove(link()));
    app.driver.wait(Duration::from_millis(100));
    assert_eq!(
        app.chosen_elements(),
        ["button"],
        "it is gone for all chats"
    );
    assert!(app.is_there(&remove(button())));

    app.asked.take();
    app.driver.click(&composer::TEXT);
    app.driver.type_text("Bigger");
    app.driver.press("enter");
    app.driver.wait(Duration::from_millis(400));
    let sent = ["send a: Bigger + element-button.png + something"];
    assert_eq!(app.asked.take(), sent);
    assert!(app.chosen_elements().is_empty() && !app.is_there(&remove(button())));
}
