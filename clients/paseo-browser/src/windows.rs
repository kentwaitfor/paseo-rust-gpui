//! The windows that pages open, which are connected with them. Nothing of them is kept.

use std::collections::BTreeMap;

use crate::browser::{Browser, BrowserId};

struct Opened {
    browser: Browser,
    by: BrowserId,
}

#[derive(Default)]
pub struct Windows(BTreeMap<BrowserId, Opened>);

impl Windows {
    pub fn get(&self, id: &BrowserId) -> Option<&Browser> {
        self.0.get(id).map(|opened| &opened.browser)
    }

    pub fn get_mut(&mut self, id: &BrowserId) -> Option<&mut Browser> {
        self.0.get_mut(id).map(|opened| &mut opened.browser)
    }

    pub fn has(&self, id: &BrowserId) -> bool {
        self.0.contains_key(id)
    }

    pub fn add(&mut self, id: BrowserId, by: BrowserId) {
        let browser = Browser::new(id.clone(), None, 0);
        self.0.insert(id, Opened { browser, by });
    }

    /// The tab that the first of them came from.
    pub fn tab_of(&self, id: BrowserId) -> BrowserId {
        match self.0.get(&id) {
            Some(opened) => self.tab_of(opened.by.clone()),
            None => id,
        }
    }

    /// Takes out `id` and what it opened. As in Electron, a window does not outlive the page that opened it.
    pub fn take_with(&mut self, id: &BrowserId) -> Vec<BrowserId> {
        let own = self.0.remove(id).map(|_| id.clone());
        let opened = self.0.iter().filter(|(_, opened)| opened.by == *id);
        let opened: Vec<_> = opened.map(|(id, _)| id.clone()).collect();
        let below = opened.iter().flat_map(|id| self.take_with(id));
        own.into_iter().chain(below).collect()
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_go_with_the_page_that_opened_them() {
        let id = |name: &str| BrowserId(name.into());
        let mut windows = Windows::default();
        windows.add(id("a"), id("tab"));
        windows.add(id("b"), id("a"));
        windows.add(id("c"), id("other"));
        assert_eq!(windows.tab_of(id("b")), id("tab"));
        assert_eq!(windows.take_with(&id("tab")), [id("a"), id("b")]);
        assert!(!windows.has(&id("b")) && windows.has(&id("c")));
        assert_eq!(windows.take_with(&id("c")), [id("c")]);
    }
}
