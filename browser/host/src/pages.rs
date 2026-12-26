//! All pages that are open. Everything here runs on Chromium's main thread.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::raw::c_int;
use std::rc::Rc;

use cef::quit_message_loop;
use paseo_browser_link::{Ask, PageAsk, PageId, PageTell, Place, View};

#[cfg(target_os = "linux")]
use crate::clipboard;
use crate::page::{Kind, Page};
use crate::tell::tell_of;

thread_local! {
    static PAGES: RefCell<BTreeMap<PageId, Rc<Page>>> = const { RefCell::new(BTreeMap::new()) };
    static LAST_POPUP: Cell<u32> = const { Cell::new(0) };
    /// Which one belongs to which wish of a page.
    static POPUPS: RefCell<BTreeMap<(PageId, c_int), PageId>> = const { RefCell::new(BTreeMap::new()) };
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
            let opened = Rc::new(Page::new(page, view, Kind::Web));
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

/// Windows that pages open have numbers from here on, and the app gives the ones below.
const FIRST_POPUP: u32 = 1 << 31;

/// Makes room for a window that a page opens.
pub fn popup(opener: &Page, popup_id: c_int, place: Place) -> Rc<Page> {
    let page = window(opener, place, Kind::Web);
    POPUPS.with_borrow_mut(|popups| popups.insert((opener.id, popup_id), page.id));
    page
}

/// Makes room for the tools for developers.
pub fn tools(of: &Page) -> Rc<Page> {
    window(of, Place::default(), Kind::Tools(of.id))
}

fn window(of: &Page, place: Place, kind: Kind) -> Rc<Page> {
    let number = PageId(FIRST_POPUP + LAST_POPUP.get());
    LAST_POPUP.set(LAST_POPUP.get() + 1);
    let view = View {
        width: place.width.unwrap_or(800),
        height: place.height.unwrap_or(600),
        scale: of.view.get().scale,
    };
    let page = Rc::new(Page::new(number, view, kind));
    PAGES.with_borrow_mut(|pages| pages.insert(number, page.clone()));
    page
}

/// The tools for this page said something to it.
pub fn hear_from_tools(page: PageId, message: &str) {
    if let Some(page) = PAGES.with_borrow(|pages| pages.get(&page).cloned()) {
        page.hear_from_tools(message);
    }
}

/// Chromium could not open it after all.
pub fn popup_failed(opener: PageId, popup_id: c_int) {
    let page = POPUPS.with_borrow_mut(|popups| popups.remove(&(opener, popup_id)));
    if let Some(page) = page {
        closed(page);
    }
}

pub fn closed(page: PageId) {
    let gone = PAGES.with_borrow_mut(|pages| pages.remove(&page));
    if let Some(gone) = gone {
        tell_of(page, PageTell::Closed);
        if let Kind::Tools(of) = gone.kind
            && let Some(of) = PAGES.with_borrow(|pages| pages.get(&of).cloned())
        {
            of.loses(page);
        }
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
