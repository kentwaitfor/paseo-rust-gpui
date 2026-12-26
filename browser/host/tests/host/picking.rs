//! The scripts with which a person chooses an element, in a real page.

use paseo_browser_link::{Button, Cursor, Held, PageAsk, PageId, PageTell, Point, ScriptId};
use serde_json::{Value, json};

use crate::program::{Program, serve};

const PICK: &str = include_str!("../../../../clients/paseo-browser/src/scripts/pick.js");
const MARK: &str = include_str!("../../../../clients/paseo-browser/src/scripts/mark.js");
const CANCEL: &str = "window.__paseoSelector.destroy()";

const ONE: PageId = PageId(1);
const ASKED: ScriptId = ScriptId(900);

const PAGE: &str = "<!doctype html><title>quiet</title><body style='margin:0;height:3000px;background:#fff'>
<form id='f' class='wide  deep last'><p>a</p>
<button onclick='document.title = \"pressed\"' style='position:absolute;left:100px;top:1100px;width:80px;height:40px;color:red'>Save it</button>
</form>";

const AT: Point = Point { x: 120., y: 110. };

impl Program {
    fn picks(&mut self) {
        self.of(
            ONE,
            PageAsk::Run {
                id: ASKED,
                script: PICK.into(),
            },
        );
        self.becomes(ONE, "!!window.__paseoSelector", true);
    }

    fn picked(&mut self) -> Value {
        self.wait_of(ONE, "the element", |tell| match tell {
            PageTell::Result { id: ASKED, result } => Some(result.clone().unwrap()),
            _ => None,
        })
    }

    fn moves(&mut self) {
        let held = Held::default();
        self.of(ONE, PageAsk::PointerMoved { at: AT, held });
    }

    fn clicks(&mut self) {
        for pressed in [true, false] {
            let click = PageAsk::Button {
                at: AT,
                button: Button::Left,
                pressed,
                clicks: 1,
                held: Held::default(),
            };
            self.of(ONE, click);
        }
    }
}

fn open() -> Program {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.see(ONE, "anything", |picture| {
        picture.at(1, 1) == [255, 255, 255]
    });
    program.run(ONE, "scrollTo(0, 1000)").unwrap();
    program
}

#[test]
fn a_click_chooses_an_element_and_does_nothing_else() {
    let mut program = open();
    program.picks();
    program.moves();
    program.wait_of(ONE, "a cross", |tell| {
        matches!(
            tell,
            PageTell::Cursor {
                cursor: Cursor::Cross
            }
        )
        .then_some(())
    });
    let label = "document.querySelector('.__paseo-hover-label').textContent";
    program.becomes(ONE, label, "button80×40");
    program.clicks();
    let told = program.picked();
    assert_eq!(told["state"], "chosen");
    let element = &told["element"];
    assert_eq!(element["tag"], "button");
    assert_eq!(element["text"], "Save it");
    assert_eq!(element["selector"], "#f > button");
    let area = json!({ "x": 100, "y": 100, "width": 80, "height": 40 });
    assert_eq!(element["boundingRect"], area);
    assert_eq!(element["scrolled"], json!({ "x": 0, "y": 1000 }));
    // As in Paseo, the page still has the class of the script then.
    let parents = json!(["form#f.wide.deep", "body", "html.__paseo-select-mode"]);
    assert_eq!(element["parentChain"], parents);
    let styles = element["computedStyles"].as_array().unwrap();
    assert!(styles.contains(&json!(["color", "rgb(255, 0, 0)"])));
    assert_eq!(styles[0][0], "display");
    let html = element["outerHTML"].as_str().unwrap();
    assert!(!html.contains("paseo-hover"), "{html}");
    // The page noticed nothing, and has nothing left of it.
    assert_eq!(program.run(ONE, "document.title").unwrap(), "quiet");
    let left = "document.querySelectorAll('[class*=__paseo], style').length";
    assert_eq!(program.run(ONE, left).unwrap(), 0);
    program.clicks();
    program.becomes(ONE, "document.title", "pressed");
}

#[test]
fn choosing_ends_without_an_element() {
    let mut program = open();
    program.picks();
    program.run(ONE, CANCEL).unwrap();
    assert_eq!(program.picked(), json!({ "state": "cancelled" }));

    program.picks();
    let escape = "document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))";
    program.run(ONE, escape).unwrap();
    assert_eq!(program.picked(), json!({ "state": "cancelled" }));

    // A page that goes away says so.
    program.picks();
    program.of(ONE, PageAsk::Reload { anew: false });
    let failed = |tell: &PageTell| match tell {
        PageTell::Result { id: ASKED, result } => Some(result.is_err()),
        _ => None,
    };
    assert!(program.wait_of(ONE, "the end", failed));
}

#[test]
fn numbers_stay_at_their_elements() {
    let mut program = open();
    let marks = |marks: Value| format!("{}({marks})", MARK.trim_end());
    let drawn = "[...document.querySelectorAll('div > div')]
        .map((badge) => [badge.textContent, badge.style.left, badge.style.top].join(' ')).join()";
    let button = json!({ "index": 2, "selector": "#f > button" });
    let gone = json!({ "index": 1, "selector": "#gone" });
    program.run(ONE, &marks(json!([gone, button]))).unwrap();
    program.becomes(ONE, drawn, "2 100px 100px");
    program.run(ONE, "scrollBy(0, 30)").unwrap();
    program.becomes(ONE, drawn, "2 100px 70px");
    let first = json!({ "index": 1, "selector": "#f > button" });
    program.run(ONE, &marks(json!([first]))).unwrap();
    program.becomes(ONE, drawn, "1 100px 70px");
    let clear = "window.__paseoAnnotationMarkers.destroy()";
    program.run(ONE, clear).unwrap();
    program.becomes(ONE, "document.querySelectorAll('div').length", 0);
}
