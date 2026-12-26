//! What a page shows and tells.

use std::net::TcpListener;
use std::thread::sleep;
use std::time::Duration;

use paseo_browser_link::{PageAsk, PageId, PageTell, View};

#[cfg(target_os = "macos")]
use crate::program::path;
use crate::program::{Program, VIEW, serve};

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

const PAGE: &str = "<!doctype html><title>First</title>
<body style='margin:0;background:#f00'>
<div style='position:absolute;left:200px;top:0;width:200px;height:300px;background:#00f'></div>";

const ONE: PageId = PageId(1);
const TWO: PageId = PageId(2);

fn address(tell: &PageTell) -> Option<String> {
    match tell {
        PageTell::Address { address } => Some(address.clone()),
        _ => None,
    }
}

fn title(tell: &PageTell) -> Option<String> {
    match tell {
        PageTell::Title { title } => Some(title.clone()),
        _ => None,
    }
}

#[test]
fn a_page_has_a_picture_an_address_and_a_title() {
    let mut program = Program::start(&[]);
    let at = format!("http://127.0.0.1:{}/", serve(PAGE));
    program.open(ONE, &at);
    assert_eq!(program.wait_of(ONE, "the address", address), at);
    program.wait_of(ONE, "the title", |tell| {
        (title(tell)? == "First").then_some(())
    });
    program.see(ONE, "both colors", |picture| {
        (picture.width, picture.height) == (400, 300)
            && picture.at(199, 299) == RED
            && picture.at(200, 0) == BLUE
    });
}

/// Without the name of a port, a Mac gives pictures as Linux does.
#[cfg(target_os = "macos")]
#[test]
fn a_mac_can_give_files_too() {
    let inbox = paseo_browser_surfaces::Inbox::open().unwrap();
    let mut program = Program::start_plain(&path(), &[], inbox);
    program.open(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.see(ONE, "both colors", |picture| {
        picture.at(199, 299) == RED && picture.at(200, 0) == BLUE
    });
    program.of(ONE, PageAsk::Close);
}

#[test]
fn a_view_changes_its_size_and_scale() {
    let mut program = Program::start(&[]);
    let at = format!("http://127.0.0.1:{}/", serve(PAGE));
    program.open(ONE, &at);
    // This one comes before Chromium has opened the page.
    let view = View {
        width: 500,
        height: 200,
        scale: 2.,
    };
    program.of(ONE, PageAsk::Resize { view });
    program.see(ONE, "the double scale", |picture| {
        (picture.width, picture.height) == (1000, 400)
            && picture.at(399, 0) == RED
            && picture.at(400, 0) == BLUE
    });
    program.of(ONE, PageAsk::Resize { view: VIEW });
    program.see(ONE, "the first size", |picture| {
        (picture.width, picture.height) == (400, 300) && picture.at(200, 0) == BLUE
    });
    program.becomes(ONE, "devicePixelRatio", 1);
}

#[test]
fn a_page_goes_to_another_one_and_back() {
    let mut program = Program::start(&[]);
    let at = format!("http://127.0.0.1:{}/", serve(PAGE));
    program.open_fully(ONE, &at);
    let other = format!("{at}other");
    program.of(
        ONE,
        PageAsk::Load {
            address: other.clone(),
        },
    );
    program.wait_of(ONE, "the way back", |tell| {
        matches!(
            tell,
            PageTell::Loading {
                loading: false,
                back: true,
                forward: false
            }
        )
        .then_some(())
    });
    program.becomes(ONE, "location.href", other);
    program.of(ONE, PageAsk::Back);
    program.wait_of(ONE, "the way forward", |tell| {
        matches!(
            tell,
            PageTell::Loading {
                loading: false,
                back: false,
                forward: true
            }
        )
        .then_some(())
    });
    program.becomes(ONE, "location.href", at);
}

#[test]
fn a_page_that_is_not_there_says_why() {
    let mut program = Program::start(&[]);
    program.open(ONE, "http://nowhere.example/");
    let (address, reason) = program.wait_of(ONE, "the failure", |tell| match tell {
        PageTell::LoadFailed { address, reason } => Some((address.clone(), reason.clone())),
        _ => None,
    });
    assert_eq!(address, "http://nowhere.example/");
    assert_eq!(reason, "ERR_NAME_NOT_RESOLVED");
    program.loaded(ONE);
    // Chromium would try again by itself.
    sleep(Duration::from_secs(2));
    let again = program.now(ONE, |tell| matches!(tell, PageTell::LoadFailed { .. }));
    assert!(!again);
}

#[test]
fn a_script_gives_its_value_or_why_it_failed() {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    let waits = "new Promise((done) => setTimeout(() => done({ now: [1, 'two'] }), 10))";
    assert_eq!(
        program.run(ONE, waits),
        Ok(serde_json::json!({ "now": [1, "two"] }))
    );
    let failure = program.run(ONE, "nothing.here").unwrap_err();
    assert!(failure.contains("nothing is not defined"), "{failure}");
}

#[test]
fn a_crash_ends_one_page_and_not_the_others() {
    let mut program = Program::start(&[]);
    let port = serve(PAGE);
    // Two sites, so that each has a program of its own.
    program.open_fully(ONE, &format!("http://127.0.0.1:{port}/"));
    program.open_fully(TWO, &format!("http://localhost:{port}/"));
    program.run(TWO, "window.mine = 1").unwrap();
    program.of(
        ONE,
        PageAsk::Load {
            address: "chrome://crash".into(),
        },
    );
    let reason = program.wait_of(ONE, "the crash", |tell| match tell {
        PageTell::PageCrashed { reason } => Some(reason.clone()),
        _ => None,
    });
    // The signal alone. With 128 more, the system would have written the memory down first, which can take long.
    #[cfg(target_os = "linux")]
    assert!(reason.ends_with("code 11"), "{reason}");
    #[cfg(not(target_os = "linux"))]
    let _ = reason;
    assert_eq!(program.run(TWO, "window.mine"), Ok(1.into()));
    program.of(ONE, PageAsk::Reload { anew: false });
    program.becomes(ONE, "document.title", "First");
}

#[test]
fn a_page_does_not_open_windows() {
    let mut program = Program::start(&[]);
    let at = format!("http://127.0.0.1:{}/", serve(PAGE));
    program.open_fully(ONE, &at);
    let opened = program.run(ONE, "open('/new') === null");
    assert_eq!(opened, Ok(true.into()));
    let wanted = program.wait_of(ONE, "the wish", |tell| match tell {
        PageTell::WantsPage { address } => Some(address.clone()),
        _ => None,
    });
    assert_eq!(wanted, format!("{at}new"));
    // These would wait for somebody in a window.
    let asked = program.run(ONE, "alert('Hello'); [confirm('Sure?'), prompt('Name?')]");
    assert_eq!(asked, Ok(serde_json::json!([false, null])));
}

#[test]
fn a_page_leaves_only_for_the_web() {
    let mut program = Program::start(&[]);
    let at = format!("http://127.0.0.1:{}/", serve(PAGE));
    program.open_fully(ONE, &at);
    let leaves = |tell: &PageTell| match tell {
        PageTell::Leaves { address } => Some(address.clone()),
        _ => None,
    };
    assert_eq!(program.wait_of(ONE, "the first one", leaves), at);
    let address = "mailto:somebody@example.com";
    let script = format!("location.href = '{address}'; 0");
    program.run(ONE, &script).unwrap();
    assert_eq!(program.wait_of(ONE, address, leaves), address);
    program.loaded(ONE);
    assert_eq!(program.run(ONE, "location.href"), Ok(at.clone().into()));
    let other = format!("{at}other");
    program.run(ONE, "location.href = '/other'; 0").unwrap();
    assert_eq!(program.wait_of(ONE, "the other one", leaves), other);
    program.becomes(ONE, "location.href", other);
}

#[test]
fn a_page_that_loads_can_be_stopped() {
    // It takes the question and never answers.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}/", silent.local_addr().unwrap());
    let mut program = Program::start(&[]);
    program.open(ONE, &at);
    program.wait_of(ONE, "the start", |tell| {
        matches!(tell, PageTell::Loading { loading: true, .. }).then_some(())
    });
    program.of(ONE, PageAsk::Stop);
    program.loaded(ONE);
}

#[test]
fn a_page_has_a_picture_of_its_own() {
    let mut program = Program::start(&[]);
    let page = "<!doctype html><link rel=icon href=/small.png>";
    let at = format!("http://127.0.0.1:{}/", serve(page));
    program.open(ONE, &at);
    let icon = program.wait_of(ONE, "the picture", |tell| match tell {
        PageTell::Icon { address } => address.clone(),
        _ => None,
    });
    assert_eq!(icon, format!("{at}small.png"));
}

#[test]
fn the_app_gets_the_picture_of_a_page() {
    let mut program = Program::start(&[]);
    let icon = "data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'><rect width='16' height='32'/></svg>";
    let page = format!("<!doctype html><link rel=icon href=\"{icon}\">");
    program.open(ONE, &format!("http://127.0.0.1:{}/", serve(page)));
    let (address, png) = program.wait_of(ONE, "the picture itself", |tell| match tell {
        PageTell::IconPicture { address, png } => Some((address.clone(), png.clone())),
        _ => None,
    });
    assert!(address.starts_with("data:image/svg+xml,"), "{address}");
    // How every PNG starts, and then a square of 64 pixels with an opacity.
    assert!(
        png.starts_with("iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAAC"),
        "{png}"
    );
}

#[test]
fn a_page_without_a_background_is_clear() {
    let mut program = Program::start(&[]);
    let page = "<!doctype html><body style='margin:0'><div style='width:9px;height:9px;background:#f00'></div>";
    program.open(ONE, &format!("http://127.0.0.1:{}/", serve(page)));
    program.see(ONE, "a clear part", |picture| {
        picture.at(4, 4) == RED && picture.is_clear(20, 20)
    });
}
