//! Choosing an element of the page.

use std::time::Duration;

use paseo_browser::{Mark, Marks};
use paseo_browser_link::{Area, CaptureId, ScriptId};
use paseo_browser_view::Picked;
use serde_json::{Value, json};

use super::*;

type Heard = Rc<RefCell<Vec<String>>>;

fn chosen() -> Value {
    json!({ "state": "chosen", "element": {
        "url": "http://localhost:3000/", "selector": "#save", "tag": "button", "text": "Save\n all",
        "outerHTML": "<button>", "computedStyles": [], "scrolled": { "x": 0, "y": 500 },
        "boundingRect": { "x": 10, "y": 20, "width": 80, "height": 30 },
        "reactSource": null, "parentChain": [], "children": [],
    } })
}

impl Person {
    fn hears_picked(&mut self) -> Heard {
        let heard = Heard::default();
        let (pane, out) = (self.pane.clone(), heard.clone());
        self.driver.update(|_, cx| {
            let hear = move |_, picked: &Picked, _: &mut gpui::App| {
                let words = |bytes: &Option<_>| {
                    let bytes: Option<&std::sync::Arc<[u8]>> = bytes.as_ref();
                    bytes.map(|bytes| String::from_utf8_lossy(bytes).into_owned())
                };
                out.borrow_mut().push(match picked {
                    Picked::Commented {
                        selection,
                        comment,
                        picture,
                    } => format!("{}: {comment}, {:?}", selection.tag, words(picture)),
                    Picked::Copied { selection, picture } => {
                        format!("copy {}, {:?}", selection.tag, words(picture))
                    }
                });
            };
            cx.subscribe(&pane, hear).detach();
        });
        heard
    }

    /// The scripts since the last time.
    fn scripts(&self) -> Vec<(ScriptId, String)> {
        let asked = self.asked_of_page().into_iter();
        let script = |ask| match ask {
            PageAsk::Run { id, script } => Some((id, script)),
            _ => None,
        };
        asked.filter_map(script).collect()
    }

    fn starts(&mut self, button: &paseo_ui::names::Name) -> ScriptId {
        self.scripts();
        self.driver.click(button);
        let scripts = self.scripts();
        let [(id, script)] = &scripts[..] else {
            panic!("{scripts:?}");
        };
        assert_eq!(script, paseo_browser::PICK);
        *id
    }

    fn answers(&mut self, id: ScriptId, result: Result<Value, String>) {
        self.tells(PageTell::Result { id, result });
    }

    /// The page was asked for this picture.
    fn wanted_picture(&self) -> (CaptureId, Area) {
        let asked = self.asked_of_page().into_iter();
        let mut asked = asked.filter_map(|ask| match ask {
            PageAsk::Capture { id, area } => Some((id, area)),
            _ => None,
        });
        asked.next().expect("a picture was asked for")
    }

    fn label(&mut self, name: &paseo_ui::names::Name) -> String {
        self.driver.heard(name).unwrap().label.unwrap_or_default()
    }
}

fn loaded_page() -> Person {
    let mut person = Person::at(Some("localhost:3000"));
    person.has_no_mac();
    person.loads(false);
    person
}

#[test]
fn a_comment_goes_with_an_element_and_its_picture() {
    let mut person = loaded_page();
    let heard = person.hears_picked();
    let id = person.starts(&names::PICK);
    assert_eq!(person.label(&names::PICK), "Cancel element selector");
    assert_eq!(person.label(&names::PICTURE), "Screenshot element");
    person.answers(id, Ok(chosen()));
    assert_eq!(person.label(&names::PICK), "Annotate element");
    let (picture, area) = person.wanted_picture();
    // From the start of the page.
    let whole = Area {
        x: 10.,
        y: 520.,
        width: 80.,
        height: 30.,
    };
    assert_eq!(area, whole);
    let card = person.driver.find(&names::CARD).expect("the card");
    assert_eq!(card.size.width, px(420.));
    assert_eq!(card.center().x, px(WIDTH / 2.));
    assert_eq!(card.bottom(), px(HEIGHT - 12.));

    let png = Some("UE5H".into());
    person.tells(PageTell::Captured { id: picture, png });
    assert!(person.driver.has_focus(&names::COMMENT));
    person.driver.type_text("Bigger");
    person.driver.press("enter");
    person.driver.type_text("Bolder");
    person.driver.click(&names::ATTACH);
    assert!(person.driver.find(&names::CARD).is_none());
    assert_eq!(heard.take(), ["button: Bigger\nBolder, Some(\"PNG\")"]);
}

#[test]
fn keys_end_the_card_wherever_the_keyboard_is() {
    let mut person = loaded_page();
    let heard = person.hears_picked();
    let id = person.starts(&names::PICK);
    person.answers(id, Ok(chosen()));
    person.driver.press("escape");
    assert!(person.driver.find(&names::CARD).is_none());
    let id = person.starts(&names::PICK);
    person.answers(id, Ok(chosen()));
    person.driver.click(&names::ADDRESS);
    // The picture is still on its way.
    person.driver.press("ctrl-enter");
    assert!(person.driver.find(&names::CARD).is_none());
    assert_eq!(heard.take(), ["button: , None"]);
    // The card is gone, and with it its keys.
    person.driver.press("ctrl-enter");
    assert!(heard.take().is_empty());
}

#[test]
fn a_press_on_the_card_is_not_for_the_page() {
    let mut person = loaded_page();
    let id = person.starts(&names::PICK);
    person.answers(id, Ok(chosen()));
    person.asked();
    person.driver.click(&names::ELEMENT);
    let button = |ask: &PageAsk| matches!(ask, PageAsk::Button { .. });
    assert!(!person.asked_of_page().iter().any(button));
    // Another element is chosen without it.
    person.starts(&names::PICTURE);
    assert!(person.driver.find(&names::CARD).is_none());
}

#[test]
fn an_element_can_be_copied() {
    let mut person = loaded_page();
    let heard = person.hears_picked();
    let id = person.starts(&names::PICTURE);
    assert_eq!(person.label(&names::PICTURE), "Cancel element selector");
    person.answers(id, Ok(chosen()));
    let (picture, _) = person.wanted_picture();
    assert!(heard.borrow().is_empty());
    person.tells(PageTell::Captured {
        id: picture,
        png: None,
    });
    assert_eq!(heard.take(), ["copy button, None"]);
    assert!(person.driver.find(&names::CARD).is_none());
}

#[test]
fn choosing_ends_in_many_ways() {
    let mut person = loaded_page();
    let ends = |person: &mut Person| {
        assert_eq!(person.label(&names::PICK), "Annotate element");
        let scripts = person.scripts();
        assert_eq!(scripts.last().unwrap().1, paseo_browser::CANCEL);
    };
    person.starts(&names::PICK);
    // As in Paseo, also the other button ends it.
    person.driver.click(&names::PICTURE);
    ends(&mut person);
    person.starts(&names::PICK);
    person.loads(true);
    ends(&mut person);
    // It cannot begin before the page is there.
    person.driver.click(&names::PICK);
    assert!(person.scripts().is_empty());
    person.loads(false);

    let id = person.starts(&names::PICK);
    person.answers(id, Err("It went away.".into()));
    assert_eq!(person.label(&names::PICK), "Annotate element");

    person.starts(&names::PICK);
    person.driver.wait(Duration::from_secs(29));
    assert_eq!(person.label(&names::PICK), "Cancel element selector");
    person.driver.wait(Duration::from_secs(2));
    ends(&mut person);
}

#[test]
fn a_page_shows_numbers_at_its_own_elements() {
    let mut person = loaded_page();
    assert!(person.scripts().is_empty(), "there are none yet");
    let mark = |number, url: &str| Mark {
        number,
        url: url.into(),
        selector: "#save".into(),
    };
    let marks = Marks(vec![mark(1, "http://b/"), mark(2, "http://localhost:3000")]);
    let set = |person: &mut Person, marks: Marks| {
        let pane = person.pane.clone();
        let set = |pane: &mut BrowserPane, cx: &mut Context<_>| pane.set_marks(marks, cx);
        person.driver.update(|_, cx| pane.update(cx, set));
        person.scripts()
    };
    let ends_with = |scripts: &[(ScriptId, String)], end: &str| {
        let [(_, script)] = scripts else {
            panic!("{scripts:?}");
        };
        assert!(script.ends_with(end), "{script}");
    };
    let two = r##")([{"index":2,"selector":"#save"}])"##;
    ends_with(&set(&mut person, marks.clone()), two);
    assert!(set(&mut person, marks).is_empty());
    // A page that loads again gets them again.
    person.loads(true);
    person.scripts();
    person.loads(false);
    ends_with(&person.scripts(), two);
    person.tells(PageTell::Address {
        address: "http://b/".into(),
    });
    let one = r##")([{"index":1,"selector":"#save"}])"##;
    ends_with(&person.scripts(), one);
    ends_with(&set(&mut person, Marks::default()), ".destroy();");
}
