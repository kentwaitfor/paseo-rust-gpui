//! All pages that are open. Everything here runs on Chromium's main thread.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use cef::quit_message_loop;
use paseo_browser_link::{Ask, PageAsk, PageId, PageTell};

#[cfg(target_os = "linux")]
use crate::clipboard;
use crate::page::Page;
use crate::tell::tell_of;

thread_local! {
    static PAGES: RefCell<BTreeMap<PageId, Rc<Page>>> = const { RefCell::new(BTreeMap::new()) };
    static LEAVING: Cell<bool> = const { Cell::new(false) };
}

pub fn perform(ask: Ask) {
    match ask {
        Ask::Open {
            page,
            address,
            view,
        } => {
            if LEAVING.get() || PAGES.with_borrow(|pages| pages.contains_key(&page)) {
                eprintln!("Page {} is not opened.", page.0);
                return;
            }
            let opened = Rc::new(Page::new(page, view));
            PAGES.with_borrow_mut(|pages| pages.insert(page, opened.clone()));
            if !opened.open(&address) {
                closed(page);
            }
        }
        Ask::Clipboard { copied } => {
            #[cfg(target_os = "linux")]
            clipboard::put(copied);
            #[cfg(not(target_os = "linux"))]
            let _ = copied;
        }
        Ask::Page { page, ask } => {
            #[cfg(target_os = "linux")]
            let Some(ask) = clipboard::holds(page, ask) else {
                return;
            };
            // Chromium calls back while it does this, so the list may not be held.
            if let Some(page) = PAGES.with_borrow(|pages| pages.get(&page).cloned()) {
                page.perform(ask);
            }
        }
        Ask::Quit => {
            LEAVING.set(true);
            let pages: Vec<_> = PAGES.with_borrow(|pages| pages.values().cloned().collect());
            leave_if_empty();
            for page in pages {
                page.perform(PageAsk::Close);
            }
        }
    }
}

pub fn closed(page: PageId) {
    let gone = PAGES.with_borrow_mut(|pages| pages.remove(&page));
    if gone.is_some() {
        tell_of(page, PageTell::Closed);
    }
    leave_if_empty();
}

/// The same as asking it to leave once more, but only after Chromium is done with what it does now.
#[cfg(target_os = "linux")]
pub fn leave_soon_if_asked() {
    if LEAVING.get() {
        crate::post(Ask::Quit);
    }
}

/// Ends the program when it should leave and no page is left.
pub fn leave_if_empty() {
    if !LEAVING.get() || !PAGES.with_borrow(BTreeMap::is_empty) {
        return;
    }
    #[cfg(target_os = "linux")]
    if clipboard::close() {
        // It comes back here when that is done.
        return;
    }
    quit_message_loop();
}

pub fn forget() {
    PAGES.take();
}
