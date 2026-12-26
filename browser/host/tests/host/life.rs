//! How it ends, and what it leaves behind.

use paseo_browser_link::{Ask, PageAsk, PageId, PageTell};

use crate::program::{Program, serve};

const PAGE: &str = "<!doctype html><title>Life</title><p>Hello
<script>addEventListener('beforeunload', (event) => event.preventDefault())</script>";

const ONE: PageId = PageId(1);
const TWO: PageId = PageId(2);

fn start() -> Program {
    let mut program = Program::start(&[]);
    let at = format!("http://127.0.0.1:{}/", serve(PAGE));
    program.open_fully(ONE, &at);
    program.open_fully(TWO, &at);
    program
}

fn closed(tell: &PageTell) -> Option<()> {
    (*tell == PageTell::Closed).then_some(())
}

#[test]
fn a_closed_page_is_gone_and_the_other_stays() {
    let mut program = start();
    program.of(ONE, PageAsk::Close);
    program.wait_of(ONE, "the end of the first page", closed);
    assert_eq!(program.run(TWO, "document.title"), Ok("Life".into()));
    // Nobody is there for this. It may not stop the ones after it.
    program.of(ONE, PageAsk::Reload { anew: false });
    assert_eq!(program.run(TWO, "1 + 1"), Ok(2.into()));
}

#[test]
fn quit_closes_everything() {
    let mut program = start();
    let programs = program.programs();
    assert!(programs.len() > 3, "{programs:?}");
    program.ask(&Ask::Quit);
    program.wait_of(ONE, "the end of the first page", closed);
    program.wait_of(TWO, "the end of the second page", closed);
    assert_eq!(program.is_gone(&programs).to_string(), "exit status: 0");
}

#[test]
fn it_leaves_when_the_app_is_gone() {
    let mut program = start();
    let programs = program.programs();
    program.hang_up();
    assert_eq!(program.is_gone(&programs).to_string(), "exit status: 0");
}

#[test]
fn it_leaves_without_a_page() {
    let mut program = Program::start(&[]);
    let programs = program.programs();
    program.hang_up();
    assert_eq!(program.is_gone(&programs).to_string(), "exit status: 0");
}

#[test]
fn it_leaves_while_a_page_opens() {
    let mut program = Program::start(&[]);
    program.open(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.ask(&Ask::Quit);
    let programs = program.programs();
    assert_eq!(program.is_gone(&programs).to_string(), "exit status: 0");
}
