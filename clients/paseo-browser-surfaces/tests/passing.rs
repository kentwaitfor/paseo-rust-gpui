//! Surfaces go through the port. Both ends are in this program.
#![cfg(target_os = "macos")]

use std::process::id;
use std::time::Duration;

use paseo_browser_link::{Buffer, PageId};
use paseo_browser_surfaces::{Inbox, Label, Outbox, Surface};

const SOON: Duration = Duration::from_millis(300);

fn label(page: u32, index: u8) -> Label {
    Label {
        page: PageId(page),
        buffer: Buffer { set: 7, index },
    }
}

#[test]
fn each_surface_is_found_by_its_label() {
    let mut inbox = Inbox::open().unwrap();
    let outbox = Outbox::find(inbox.name()).unwrap();
    let sizes = [(label(1, 0), 30), (label(1, 1), 31), (label(2, 0), 32)];
    for (label, width) in sizes {
        outbox
            .send(label, &Surface::new(width, 20).unwrap())
            .unwrap();
    }
    for (label, width) in sizes.into_iter().rev() {
        let surface = inbox.take(label, id(), SOON).unwrap();
        assert_eq!((surface.width(), surface.height()), (width, 20));
        assert_eq!(surface.bytes().unwrap().len(), width as usize * 20 * 4);
    }
    assert!(inbox.take(label(1, 0), id(), SOON).is_err(), "it was taken");
}

#[test]
fn a_page_that_changes_its_size_quickly_waits_for_nobody() {
    let inbox = Inbox::open().unwrap();
    let outbox = Outbox::find(inbox.name()).unwrap();
    for page in 0..200 {
        outbox
            .send(label(page, 0), &Surface::new(1, 1).unwrap())
            .unwrap();
    }
}

#[test]
fn nothing_is_taken_from_another_program() {
    let mut inbox = Inbox::open().unwrap();
    let outbox = Outbox::find(inbox.name()).unwrap();
    outbox
        .send(label(1, 0), &Surface::new(10, 10).unwrap())
        .unwrap();
    assert!(inbox.take(label(1, 0), id() + 1, SOON).is_err());
}

#[test]
fn an_app_that_is_gone_is_not_found() {
    let name = Inbox::open().unwrap().name().to_owned();
    assert!(Outbox::find(&name).is_err());
}
