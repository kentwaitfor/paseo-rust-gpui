//! What pages copy and paste.

use paseo_browser_link::{Ask, Button, Copied, Held, PageAsk, PageId, Tell};

use crate::input::{click, press};
use crate::program::{Program, serve};

const PAGE: &str = "<!doctype html><title>Clipboard</title>
<style>body { margin: 0; background: green } * { position: absolute; left: 0; width: 200px; height: 40px }
html, body { position: static; width: auto; height: auto }</style>
<input style='top:0' value='from the page'>
<button style='top:50px' onclick='navigator.clipboard.writeText(\"by a button\")'>Copy</button>
<div style='top:100px' id=pasted tabindex=0></div>
<script>
  addEventListener('paste', (event) => {
    const data = event.clipboardData;
    pasted.textContent = [data.getData('text/plain'), ...[...data.files].map((file) => file.type)].join();
  });
</script>";

const ONE: PageId = PageId(1);
const GREEN: [u8; 3] = [0, 128, 0];
const CONTROL: Held = Held {
    shift: false,
    control: true,
    alt: false,
    platform: false,
    button: None,
};
/// One white pixel.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4////fwAJ+wP9KobjigAAAABJRU5ErkJggg==";

fn start() -> Program {
    let mut program = Program::start(&[]);
    program.open_fully(ONE, &format!("http://127.0.0.1:{}/", serve(PAGE)));
    program.of(ONE, PageAsk::Focus { focused: true });
    program.see(ONE, "the page", |picture| picture.at(300, 200) == GREEN);
    program
}

fn text(text: &str) -> Copied {
    Copied {
        text: Some(text.into()),
        png: None,
    }
}

fn copied(program: &mut Program) -> Copied {
    program.wait("what was copied", |tell| match tell {
        Tell::Copied { copied } => Some(copied.clone()),
        _ => None,
    })
}

#[test]
fn the_app_gets_what_a_page_copies() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 20.);
    press(&mut program, "a", None, CONTROL);
    press(&mut program, "c", None, CONTROL);
    assert_eq!(copied(&mut program), text("from the page"));
    click(&mut program, Button::Left, 20., 70.);
    assert_eq!(copied(&mut program), text("by a button"));
}

#[test]
fn a_page_pastes_what_the_app_has() {
    let mut program = start();
    click(&mut program, Button::Left, 20., 120.);
    for now in ["first", "second\nline ✓"] {
        program.ask(&Ask::Clipboard { copied: text(now) });
        press(&mut program, "v", None, CONTROL);
        program.becomes(ONE, "pasted.textContent", now);
    }
    let copied = Copied {
        text: None,
        png: Some(PNG.into()),
    };
    program.ask(&Ask::Clipboard { copied });
    press(&mut program, "v", None, CONTROL);
    program.becomes(ONE, "pasted.textContent", ",image/png");
    // The app knows all of this already.
    assert!(!program.has_told(|tell| matches!(tell, Tell::Copied { .. })));
}
