//! What a page asks of the window that it is in.

use std::fs;

use paseo_browser_link::{
    Button, Edit, FileWish, Held, Menu, Message, PageAsk, PageId, PageTell, Place, Point,
    QuestionId, Tell, Writing,
};

use crate::input::{click, press};
use crate::program::{Program, folder, serve};

const PAGE: &str = "<!doctype html><title>Window</title>
<style>body { margin: 0; background: green } * { position: absolute; left: 0; width: 200px; height: 40px }
html, body { position: static; width: auto; height: auto }</style>
<input style='top:0' value='some text'>
<a style='top:50px' href='https://example.invalid/there'>A link</a>
<img style='top:100px' src='data:image/svg+xml,<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"3\" height=\"2\"/>'>
<input style='top:150px' type=file multiple>
<button style='top:200px' onclick='document.documentElement.requestFullscreen()'>Large</button>
<button style='top:250px' id=any>Any</button>
<div style='top:300px' id=told></div>
<script>
  let keys = [];
  addEventListener('keydown', (event) => { if (event.key === 'j') event.preventDefault() });
</script>";

/// Whether the tools show the page's link, also deep in their own parts.
const SEES_LINK: &str = "(() => { const look = (at) => at.textContent.includes('example.invalid')
    || [...at.querySelectorAll('*')].some((one) => one.shadowRoot && look(one.shadowRoot)); return look(document.body) })()";

/// Chromium learns only with the next picture whether a text has the focus.
const SHOWN: &str = "new Promise((done) =>
    requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(() => done(0), 50))))";

const ONE: PageId = PageId(1);
const GREEN: [u8; 3] = [0, 128, 0];
const CONTROL: Held = Held {
    shift: false,
    control: true,
    alt: false,
    platform: false,
    button: None,
};

fn start() -> Program {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.of(ONE, PageAsk::Focus { focused: true });
    program.see(ONE, "the page", |picture| picture.at(300, 200) == GREEN);
    program
}

/// A click on a button that runs this.
fn click_for(program: &mut Program, script: &str) {
    program
        .run(ONE, &format!("any.onclick = () => {{ {script} }}; 0"))
        .unwrap();
    click(program, Button::Left, 20., 270.);
}

fn menu(program: &mut Program, y: f32) -> Menu {
    click(program, Button::Right, 20., y);
    let (at, menu) = program.wait_of(ONE, "a menu", |tell| match tell {
        PageTell::Menu { at, menu } => Some((*at, menu.clone())),
        _ => None,
    });
    assert_eq!(at, Point { x: 20., y });
    menu
}

fn says(program: &mut Program) -> (QuestionId, Message) {
    program.wait_of(ONE, "a message", |tell| match tell {
        PageTell::Says { question, message } => Some((*question, message.clone())),
        _ => None,
    })
}

fn wants_files(program: &mut Program) -> (QuestionId, FileWish) {
    program.wait_of(ONE, "a wish for files", |tell| match tell {
        PageTell::WantsFiles { question, wish } => Some((*question, wish.clone())),
        _ => None,
    })
}

#[test]
fn a_menu_says_what_it_is_for() {
    let mut program = start();
    let link = menu(&mut program, 60.);
    assert_eq!(link.link.as_deref(), Some("https://example.invalid/there"));
    assert_eq!((link.image, link.writing), (None, None));
    let image = menu(&mut program, 120.).image.unwrap();
    assert!(image.starts_with("data:image/svg+xml,"), "{image}");
    assert_eq!(menu(&mut program, 350.), Menu::default());

    select_the_text(&mut program);
    let writing = menu(&mut program, 20.);
    assert!(writing.selected);
    assert_eq!(
        writing.writing,
        Some(Writing {
            can_cut: true,
            can_copy: true
        })
    );
}

/// A click takes back what is selected, so it has to come first.
fn select_the_text(program: &mut Program) {
    click(program, Button::Left, 20., 20.);
    let edit = Edit::SelectAll;
    program.of(ONE, PageAsk::Edit { edit });
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "replaces what is on the clipboard")]
fn a_text_can_be_cut_and_pasted() {
    let mut program = start();
    select_the_text(&mut program);
    program.of(ONE, PageAsk::Edit { edit: Edit::Cut });
    program.becomes(ONE, "document.querySelector('input').value", "");
    program.of(ONE, PageAsk::Edit { edit: Edit::Paste });
    program.becomes(ONE, "document.querySelector('input').value", "some text");
}

#[test]
#[cfg_attr(target_os = "macos", ignore = "replaces what is on the clipboard")]
fn a_picture_can_be_copied() {
    let mut program = start();
    let address = menu(&mut program, 120.).image.unwrap();
    program.of(ONE, PageAsk::CopyImage { address });
    let png = program.wait("the picture", |tell| match tell {
        Tell::Copied { copied } => copied.png.clone(),
        _ => None,
    });
    assert!(png.starts_with("iVBORw0KGgo"), "{png}");
}

#[test]
fn messages_wait_for_an_answer() {
    let mut program = start();
    click_for(&mut program, "alert('Hello'); told.textContent = 'read'");
    let (question, message) = says(&mut program);
    let hello = Message {
        text: "Hello".into(),
        asks: false,
    };
    assert_eq!(message, hello);
    program.of(
        ONE,
        PageAsk::Answer {
            question,
            yes: true,
        },
    );
    program.becomes(ONE, "told.textContent", "read");
    for yes in [true, false] {
        click_for(&mut program, "told.textContent = confirm('Sure?')");
        let (question, message) = says(&mut program);
        assert!(message.asks);
        program.of(ONE, PageAsk::Answer { question, yes });
        program.becomes(ONE, "told.textContent", yes.to_string());
    }
    // Paseo has none of these, so a page hears "nothing" at once.
    click_for(&mut program, "told.textContent = String(prompt('Name?'))");
    program.becomes(ONE, "told.textContent", "null");
}

#[test]
fn a_page_can_close_while_it_waits() {
    let mut program = start();
    click_for(&mut program, "alert('Hello')");
    says(&mut program);
    program.of(ONE, PageAsk::Close);
    program.wait_of(ONE, "the end", |tell| {
        (*tell == PageTell::Closed).then_some(())
    });
    program.ask(&paseo_browser_link::Ask::Quit);
    let programs = program.programs();
    assert!(program.is_gone(&programs).success());
}

#[test]
fn a_page_that_wants_to_stay_does_so() {
    let mut program = start();
    click_for(
        &mut program,
        "addEventListener('beforeunload', (event) => event.preventDefault()); told.textContent = 'here'",
    );
    program.becomes(ONE, "told.textContent", "here");
    program.of(ONE, PageAsk::Reload { anew: false });
    program.wait_of(ONE, "the wish to leave", |tell| {
        matches!(tell, PageTell::Leaves { .. }).then_some(())
    });
    assert_eq!(program.run(ONE, "told.textContent"), Ok("here".into()));
}

#[test]
fn a_page_gets_the_files_that_were_chosen() {
    let mut program = start();
    let folder = folder();
    let files = ["one.txt", "two.txt"].map(|name| folder.join(name));
    for file in &files {
        fs::write(file, "Hello").unwrap();
    }
    let names = "[...document.querySelector('[type=file]').files].map((file) => file.name).join()";
    click(&mut program, Button::Left, 20., 170.);
    let (question, wish) = wants_files(&mut program);
    assert_eq!(wish, FileWish::Several);
    program.of(
        ONE,
        PageAsk::Files {
            question,
            files: files.to_vec(),
        },
    );
    program.becomes(ONE, names, "one.txt,two.txt");
    click(&mut program, Button::Left, 20., 170.);
    let (question, _) = wants_files(&mut program);
    program.of(
        ONE,
        PageAsk::Files {
            question,
            files: Vec::new(),
        },
    );
    // It can be asked again after a no.
    click(&mut program, Button::Left, 20., 170.);
    wants_files(&mut program);
}

#[test]
fn a_download_goes_where_the_person_wants() {
    let mut program = start();
    let to = folder().join("saved.txt");
    let save = "const link = document.createElement('a'); link.download = 'notes.txt';
        link.href = 'data:text/plain,Hello'; link.click()";
    click_for(&mut program, save);
    let (question, wish) = wants_files(&mut program);
    let name = "notes.txt".to_owned();
    assert_eq!(wish, FileWish::Save { name });
    program.of(
        ONE,
        PageAsk::Files {
            question,
            files: Vec::new(),
        },
    );
    let address = format!("http://127.0.0.1:{}/page.html", serve("Hello"));
    program.of(ONE, PageAsk::Download { address });
    let (question, wish) = wants_files(&mut program);
    let name = "page.html".to_owned();
    assert_eq!(wish, FileWish::Save { name });
    program.of(
        ONE,
        PageAsk::Files {
            question,
            files: vec![to.clone()],
        },
    );
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while fs::read_to_string(&to).ok().as_deref() != Some("Hello") {
        assert!(std::time::Instant::now() < end, "nothing was saved");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(program.run(ONE, "document.title"), Ok("Window".into()));
}

#[test]
fn a_window_of_a_page_stays_connected_with_it() {
    let mut program = start();
    click_for(
        &mut program,
        "popup = open('about:blank', 'sign-in', 'width=300,height=200,left=5'); popup.document.title = 'Popup'",
    );
    let (popup, place) = program.wait_of(ONE, "a window", |tell| match tell {
        PageTell::Popup { page, place } => Some((*page, *place)),
        _ => None,
    });
    assert_eq!(
        place,
        Place {
            x: Some(5),
            y: None,
            width: Some(300),
            height: Some(200)
        }
    );
    program.becomes(popup, "document.title", "Popup");
    program.becomes(popup, "innerWidth", 300);
    program
        .run(popup, "document.body.style.background = 'green'; 0")
        .unwrap();
    program.see(popup, "the window", |picture| picture.at(5, 5) == GREEN);
    program
        .run(popup, "opener.told.textContent = 'signed in'; 0")
        .unwrap();
    program.becomes(ONE, "told.textContent", "signed in");
    program.run(ONE, "popup.close(); 0").unwrap();
    program.wait_of(popup, "the end of the window", |tell| {
        (*tell == PageTell::Closed).then_some(())
    });
    program.becomes(ONE, "popup.closed", true);

    // Without a name or a size it is a tab.
    click_for(&mut program, "open('http://localhost/tab', '_blank')");
    let address = program.wait_of(ONE, "a tab", |tell| match tell {
        PageTell::WantsPage { address } => Some(address.clone()),
        _ => None,
    });
    assert_eq!(address, "http://localhost/tab");
}

#[test]
fn a_page_can_take_the_whole_screen_but_nothing_that_needs_a_yes() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 220.);
    let is = |on| move |tell: &PageTell| (*tell == PageTell::Fullscreen { on }).then_some(());
    program.wait_of(ONE, "the whole screen", is(true));
    program.becomes(ONE, "document.fullscreenElement !== null", true);
    program.of(ONE, PageAsk::LeaveFullscreen);
    program.wait_of(ONE, "the end of that", is(false));
    program.becomes(ONE, "document.fullscreenElement", serde_json::Value::Null);

    let asked = "Notification.requestPermission()";
    assert_eq!(program.run(ONE, asked), Ok("denied".into()));
    let place = "new Promise((done) => navigator.geolocation.getCurrentPosition(() => done(0), (error) => done(error.code)))";
    assert_eq!(program.run(ONE, place), Ok(1.into()));
    let microphone = "navigator.mediaDevices.getUserMedia({ audio: true }).then(() => 'given', (error) => error.name)";
    let answer = program.run(ONE, microphone).unwrap();
    assert!(
        answer == "NotAllowedError" || answer == "NotFoundError",
        "{answer}"
    );
}

#[test]
fn keys_that_a_page_does_not_use_come_back() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 20.);
    program.becomes(ONE, "document.activeElement.tagName", "INPUT");
    program.run(ONE, SHOWN).unwrap();
    // The page takes the first one, and the text the second. On a Mac, that one goes to the start of the line.
    press(&mut program, "j", None, CONTROL);
    press(&mut program, "a", None, CONTROL);
    // On a Mac, a text would take Ctrl+K as well.
    let other = if cfg!(target_os = "macos") { "m" } else { "k" };
    press(&mut program, other, None, CONTROL);
    let unused = |tell: &PageTell| match tell {
        PageTell::KeyUnused {
            key, held, writes, ..
        } => Some((key.name.clone(), *held, *writes)),
        _ => None,
    };
    let key = program.wait_of(ONE, "an unused key", unused);
    assert_eq!(key, (other.into(), CONTROL, true));
    // Outside of a text, nobody needs it. Elsewhere than on a Mac, Ctrl+A then selects the page.
    let outside = if cfg!(target_os = "macos") { "a" } else { "k" };
    program
        .run(ONE, "document.activeElement.blur(); 0")
        .unwrap();
    program.run(ONE, SHOWN).unwrap();
    press(&mut program, outside, None, CONTROL);
    let key = program.wait_of(ONE, "a key outside of the text", unused);
    assert_eq!(key, (outside.into(), CONTROL, false));
}

#[test]
fn the_tools_for_developers_are_a_page_of_their_own() {
    let mut program = start();
    let open = |program: &mut Program| {
        program.of(ONE, PageAsk::OpenTools);
        program.wait_of(ONE, "the tools", |tell| match tell {
            PageTell::Tools { page } => Some(*page),
            _ => None,
        })
    };
    let tools = open(&mut program);
    program.wait_of(tools, "their title", |tell| match tell {
        PageTell::Title { title } => title.contains("DevTools").then_some(()),
        _ => None,
    });
    // They know the page: its link is in the tree of elements.
    program.becomes(tools, SEES_LINK, true);
    program.see(tools, "something in them", |picture| {
        let first = picture.at(0, 0);
        (0..picture.width).any(|x| picture.at(x, 10) != first)
    });
    assert_eq!(open(&mut program), tools);
    program.of(tools, PageAsk::Close);
    program.wait_of(tools, "their end", |tell| {
        (*tell == PageTell::Closed).then_some(())
    });
    let again = open(&mut program);
    assert_ne!(again, tools);
    // They go with their page.
    program.of(ONE, PageAsk::Close);
    program.wait_of(again, "the end of all", |tell| {
        (*tell == PageTell::Closed).then_some(())
    });
}

/// It does all this by itself, and tells in its title what came of it.
const BUSY: &str = "<title>-</title><script>(async () => {
  const attempt = async (act) => {
    try { document.title += (await act()) ? ' yes' : ' no'; } catch { document.title += ' no'; }
  };
  await attempt(() => navigator.clipboard.writeText('x').then(() => true));
  await attempt(() => document.documentElement.requestFullscreen().then(() => true));
  await attempt(() => open('/window', 'name', 'width=300'));
  await attempt(() => open('/tab'));
  document.title += ' done';
})()</script>";

#[test]
#[cfg_attr(target_os = "macos", ignore = "replaces what is on the clipboard")]
fn a_page_needs_a_press_for_the_clipboard_and_the_screen_but_not_for_windows() {
    let mut program = Program::start(&[]);
    let at = format!("http://127.0.0.1:{}/", serve(BUSY));
    program.open(ONE, &at);
    program.wait_of(ONE, "a window", |tell| {
        matches!(tell, PageTell::Popup { .. }).then_some(())
    });
    program.wait_of(ONE, "a tab", |tell| {
        matches!(tell, PageTell::WantsPage { .. }).then_some(())
    });
    let title = program.wait_of(ONE, "the end", |tell| match tell {
        PageTell::Title { title } if title.ends_with("done") => Some(title.clone()),
        _ => None,
    });
    // It gets no tab to talk to.
    assert_eq!(title, "- no no yes no done");
}
