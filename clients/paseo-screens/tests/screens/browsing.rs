//! Web pages in tabs, with a stand-in for the program that has them.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use async_channel::{Sender, unbounded};
use paseo_browser::{BrowserId, Engine, Told};
use paseo_browser_link::{Ask, Held, Key, PageAsk, PageId, PageTell, Tell};
use paseo_browser_view::{Start, names as browser};
use paseo_new_tab_view::names as new_tab;
use paseo_shortcuts::Action;
use paseo_ui::device::Device;
use paseo_ui::driver::Driver;
use paseo_ui::names::{self, Name};
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::storage;
use paseo_ui::theme::Preference;
use paseo_workspaces::{Launch, Layouts, Subject, WorkspaceKey};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::panes::{kept, right, tab};
use super::{App, Memory, PHONE, WIDE, agent, agent_tab, host, row};

#[derive(Clone, Default)]
pub struct Program {
    asked: Rc<RefCell<Vec<Ask>>>,
    tells: Rc<RefCell<Option<Sender<Told>>>>,
}

impl Engine for Program {
    fn ask(&mut self, ask: &Ask) {
        self.asked.borrow_mut().push(ask.clone());
    }
}

impl Program {
    fn start(&self) -> Start {
        let own = self.clone();
        Box::new(move || {
            let (sender, told) = unbounded();
            own.tells.replace(Some(sender));
            Ok((Box::new(own.clone()), told))
        })
    }

    /// The addresses of the pages that opened since the last time.
    pub fn opened(&self) -> Vec<String> {
        let opened = |ask| match ask {
            Ask::Open { address, .. } => Some(address),
            _ => None,
        };
        self.asked.take().into_iter().filter_map(opened).collect()
    }

    /// What the pages were asked since the last time.
    pub fn asks(&self) -> Vec<PageAsk> {
        let of_page = |ask| match ask {
            Ask::Page { ask, .. } => Some(ask),
            _ => None,
        };
        self.asked.take().into_iter().filter_map(of_page).collect()
    }

    fn has_closed(&self, page: u32) -> bool {
        let close = Ask::Page {
            page: PageId(page),
            ask: PageAsk::Close,
        };
        self.asked.borrow().contains(&close)
    }
}

/// With workspace "one" open, whose agent is "a".
pub fn browsing(memory: &Rc<Memory>) -> (App, Program) {
    let program = Program::default();
    let start = program.start();
    let device = Device {
        storage: memory.clone(),
        keyboard: Keyboard::Other,
        ..Device::forgetful()
    };
    let mut app = App::open_with(|view| {
        Driver::open_on(device, WIDE, Preference::Auto, move |window, cx| {
            paseo_screens::init(cx);
            paseo_screens::browse_with(start, cx);
            view(window, cx)
        })
    });
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app.look_away();
    (app, program)
}

impl App {
    pub fn page_tells(&mut self, program: &Program, page: u32, tell: PageTell) {
        let tells = program.tells.borrow().clone().expect("it runs");
        let page = PageId(page);
        let told = Told::Said(Tell::Page { page, tell });
        tells.send_blocking(told).expect("somebody hears it");
        self.driver.wait(Duration::from_millis(20));
    }

    /// The tabs with web pages, from left to right. As in the original, each says its address.
    fn web_tabs(&mut self) -> Vec<(Subject, String)> {
        let kept = self.driver.update(|_, cx| storage(cx).read(Layouts::NAME));
        let key = WorkspaceKey {
            host: host(),
            id: "one".into(),
        };
        let open = Layouts::read(kept.as_deref()).tabs(&key).open();
        let is_web = |tab: &Subject| matches!(tab, Subject::Browser(_));
        let mut told = vec![];
        for tab in open.into_iter().filter(is_web) {
            let heard = self.driver.heard(&list::tab(&tab)).expect("a tab");
            assert_eq!(heard.role, "Button");
            told.push((tab, heard.label.unwrap_or_default()));
        }
        told
    }

    pub fn page_addresses(&mut self) -> Vec<String> {
        self.web_tabs().into_iter().map(|(_, says)| says).collect()
    }

    /// The title of the second tab, from the list that a narrow window has.
    fn title_in_list(&mut self) -> String {
        self.driver.resize(PHONE);
        self.driver.click(&list::SWITCHER_BUTTON);
        self.driver.wait(Duration::from_secs(1));
        let option = Name::of(list::SWITCHER.as_str(), "option-1");
        let heard = self.driver.heard(&option).expect("a tab in the list");
        self.driver.press("escape");
        self.driver.wait(Duration::from_secs(1));
        self.driver.resize(WIDE);
        heard.label.unwrap_or_default()
    }
}

fn row_of_browser() -> Name {
    new_tab::launch(Launch::Browser)
}

#[test]
fn a_new_tab_becomes_a_web_page() {
    let (mut app, program) = browsing(&Rc::default());
    app.act(Action::NewTab);
    app.driver.click(&row_of_browser());
    assert_eq!(app.page_addresses(), ["about:blank"]);
    assert!(!app.is_there(&new_tab::PAGE));
    assert_eq!(program.opened(), ["about:blank"]);

    app.driver.click(&browser::ADDRESS);
    app.driver.type_text("localhost:3000");
    app.driver.press("enter");
    assert_eq!(app.page_addresses(), ["http://localhost:3000"]);
    assert_eq!(app.title_in_list(), "localhost");
    let title = "Shop".to_owned();
    app.page_tells(&program, 1, PageTell::Title { title });
    assert_eq!(app.title_in_list(), "Shop");
    let own = app.web_tabs();

    // The page goes on while another tab is to see, and ends with its own.
    app.driver.click(&agent_tab("a"));
    assert!(!app.is_there(&browser::ADDRESS) && !program.has_closed(1));
    app.driver.click(&list::tab(&own[0].0));
    assert!(app.is_there(&browser::ADDRESS));
    assert_eq!(program.opened(), [""; 0]);
    app.driver.click(&list::close_tab(&own[0].0));
    assert!(app.web_tabs().is_empty() && program.has_closed(1));
}

#[test]
fn the_menu_for_new_tabs_opens_web_pages() {
    let (mut app, program) = browsing(&Rc::default());
    app.driver.click(&list::NEW_TAB);
    app.driver.click(&list::NEW_BROWSER);
    assert_eq!(app.web_tabs().len(), 1);
    assert_eq!(program.opened(), ["about:blank"]);
}

#[test]
fn nothing_offers_web_pages_where_there_are_none() {
    let mut app = App::open(WIDE);
    app.tell(vec![agent("a", "one", &json!({}))]);
    app.driver.click(&row("one"));
    app.driver.press("ctrl-shift-b");
    app.driver.press("cmd-shift-b");
    assert!(app.web_tabs().is_empty());
    app.act(Action::NewTab);
    assert!(app.is_there(&new_tab::PAGE) && !app.is_there(&row_of_browser()));
    app.driver.click(&list::NEW_TAB);
    assert!(app.is_there(&list::NEW_TERMINAL) && !app.is_there(&list::NEW_BROWSER));
}

#[test]
fn web_pages_are_there_after_the_next_start() {
    let memory = Rc::new(Memory::default());
    let (mut app, program) = browsing(&memory);
    app.driver.press("ctrl-shift-b");
    app.driver.press("ctrl-l");
    app.driver.type_text("example.com/a");
    app.driver.press("enter");
    let title = "Example".to_owned();
    app.page_tells(&program, 1, PageTell::Title { title });
    let before = app.web_tabs();
    drop(app);

    let (mut app, program) = browsing(&memory);
    assert_eq!(app.web_tabs(), before);
    assert_eq!(before[0].1, "https://example.com/a");
    assert_eq!(app.title_in_list(), "Example");
    assert_eq!(program.opened(), ["https://example.com/a"]);
}

#[test]
fn a_page_opens_another_one_in_the_pane_of_the_user() {
    let memory = kept(&[tab("browser", "x")], &[tab("agent", "a")]);
    let (mut app, program) = browsing(&memory);
    let beside = app.within(&right());
    app.driver.click_at(beside);
    // Nobody knows more of this tab, as when Paseo lost it.
    assert_eq!(app.page_addresses(), ["about:blank"]);
    app.driver.press("ctrl-shift-b");
    assert_eq!(program.opened(), ["about:blank"]);
    for (address, tabs) in [("https://example.com/b", 3), ("file:///etc", 3)] {
        let address = address.into();
        app.page_tells(&program, 1, PageTell::WantsPage { address });
        assert_eq!(app.web_tabs().len(), tabs);
    }
    assert_eq!(program.opened(), ["https://example.com/b"]);
    let new = app.web_tabs().pop().expect("the new one").0;
    let (new, right) = (app.place(&list::tab(&new)), app.place(&right()));
    assert!(right.contains(&new.center()));
}

#[test]
fn keys_go_to_the_page_of_the_user() {
    let (mut app, program) = browsing(&Rc::default());
    app.driver.press("ctrl-shift-b");
    program.asked.take();
    let has_reloaded = || {
        let reloads = |ask: &Ask| {
            matches!(
                ask,
                Ask::Page {
                    ask: PageAsk::Reload { .. },
                    ..
                }
            )
        };
        program.asked.take().iter().any(reloads)
    };
    app.driver.press("ctrl-r");
    assert!(has_reloaded());
    app.driver.click(&agent_tab("a"));
    app.driver.press("ctrl-r");
    assert!(!has_reloaded());
}

#[test]
fn a_page_has_its_keys_before_the_app() {
    let (mut app, program) = browsing(&Rc::default());
    app.act(Action::NewTab);
    app.driver.click(&row_of_browser());
    let Subject::Browser(id) = app.web_tabs()[0].0.clone() else {
        panic!("not a page");
    };
    app.driver.click(&browser::page(&BrowserId(id)));
    app.driver.press("ctrl-b");
    assert!(app.is_there(&names::SIDEBAR));
    let unused = PageTell::KeyUnused {
        key: Key::named("b"),
        repeated: false,
        held: Held {
            control: true,
            ..Held::default()
        },
        writes: false,
    };
    app.page_tells(&program, 1, unused);
    app.driver.wait(Duration::from_secs(1));
    assert!(!app.is_there(&names::SIDEBAR));
}
