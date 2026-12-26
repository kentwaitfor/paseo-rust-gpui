//! Where the address of a script's service opens.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use paseo_screens::Services;
use paseo_settings::ServiceUrls;
use paseo_ui::question::{NO, QUESTION, TICK, YES};
use paseo_workspaces_view::names as list;
use serde_json::json;

use super::App;
use super::browsing::{Program, browsing};
use super::scripts::script;

const ADDRESS: &str = "http://localhost:3000";
const OUTSIDE: &str = "http://localhost:3000/";

/// Presses the button of a service that opens its address.
fn open(app: &mut App) {
    app.tell_scripts(&json!([script("web", "running")]));
    app.driver.click(&list::SCRIPTS_BUTTON);
    app.press_script("open");
    app.driver.wait(Duration::from_millis(200));
}

/// Gives what the app was told to keep.
fn chosen(app: &mut App, chosen: ServiceUrls) -> Rc<RefCell<Vec<ServiceUrls>>> {
    let kept = Rc::new(RefCell::new(vec![]));
    let own = kept.clone();
    let services = Services::new(chosen, move |chosen, _| own.borrow_mut().push(chosen));
    app.driver.update(|_, cx| services.set(cx));
    kept
}

fn start() -> (App, Program) {
    browsing(&Rc::default())
}

#[test]
fn the_user_is_asked_where_it_opens() {
    let (mut app, program) = start();
    let kept = chosen(&mut app, ServiceUrls::Ask);
    open(&mut app);
    assert!(app.is_there(&QUESTION));
    app.driver.click(&YES);
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(program.opened(), [ADDRESS]);
    assert_eq!(app.driver.opened_url(), None);

    open(&mut app);
    app.driver.click(&NO);
    app.driver.wait(Duration::from_millis(200));
    assert_eq!(app.driver.opened_url().as_deref(), Some(OUTSIDE));
    assert!(program.opened().is_empty() && kept.borrow().is_empty());
}

#[test]
fn a_tick_keeps_the_answer() {
    let (mut app, program) = start();
    let kept = chosen(&mut app, ServiceUrls::Ask);
    for (button, right) in [(NO, ServiceUrls::External), (YES, ServiceUrls::InApp)] {
        open(&mut app);
        app.driver.click(&TICK);
        app.driver.click(&button);
        app.driver.wait(Duration::from_millis(200));
        assert_eq!(kept.take(), [right]);
    }
    // Ticking it twice is as not at all.
    open(&mut app);
    app.driver.click(&TICK);
    app.driver.click(&TICK);
    app.driver.click(&YES);
    app.driver.wait(Duration::from_millis(200));
    assert!(kept.borrow().is_empty());
    assert_eq!(program.opened(), [ADDRESS; 2]);
}

#[test]
fn nobody_is_asked_who_has_chosen() {
    let (mut app, program) = start();
    chosen(&mut app, ServiceUrls::InApp);
    open(&mut app);
    assert!(!app.is_there(&QUESTION));
    assert_eq!(program.opened(), [ADDRESS]);
    chosen(&mut app, ServiceUrls::External);
    open(&mut app);
    assert!(!app.is_there(&QUESTION));
    assert_eq!(app.driver.opened_url().as_deref(), Some(OUTSIDE));
}

#[test]
fn it_opens_outside_where_there_are_no_browser_tabs() {
    let mut app = super::with_terminals(&[]);
    open(&mut app);
    assert!(!app.is_there(&QUESTION));
    assert_eq!(app.driver.opened_url().as_deref(), Some(OUTSIDE));
}
