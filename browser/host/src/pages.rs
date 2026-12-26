//! All pages that are open. Everything here runs on Chromium's main thread.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use cef::quit_message_loop;
use paseo_browser_link::{Ask, PageAsk, PageId, PageTell};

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
        Ask::Page { page, ask } => {
            // Chromium calls back while it does this, so the list may not be held.
            if let Some(page) = PAGES.with_borrow(|pages| pages.get(&page).cloned()) {
                page.perform(ask);
            }
        }
        Ask::Quit => {
            LEAVING.set(true);
            let pages: Vec<_> = PAGES.with_borrow(|pages| pages.values().cloned().collect());
            if pages.is_empty() {
                quit_message_loop();
            }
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
    if LEAVING.get() && PAGES.with_borrow(BTreeMap::is_empty) {
        quit_message_loop();
    }
}

pub fn forget() {
    PAGES.take();
}
