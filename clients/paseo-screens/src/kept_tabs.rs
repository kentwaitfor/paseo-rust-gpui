//! The tabs of all workspaces and what is beside them for the next start, for all windows of the
//! app.
//!
//! In Paseo, each window writes over what the others keep. Here all of them go into the same
//! layouts, and for a workspace that is open in two windows the last change counts.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gpui::{App, Global};
use paseo_ui::storage::storage;
use paseo_workspaces::{Explorer, Layouts, Tabs, WorkspaceKey};

pub(crate) struct KeptTabs {
    shared: Rc<RefCell<Layouts>>,
    /// Only what this window kept, which tells whether it has news.
    own: Layouts,
}

/// The windows hold it.
struct Shared(Weak<RefCell<Layouts>>);

impl Global for Shared {}

impl KeptTabs {
    pub(crate) fn of(cx: &mut App) -> Self {
        let shared = cx.try_global::<Shared>();
        let shared = shared.and_then(|shared| shared.0.upgrade());
        let shared = shared.unwrap_or_else(|| {
            let layouts = Layouts::read(storage(cx).read(Layouts::NAME).as_deref());
            let shared = Rc::new(RefCell::new(layouts));
            cx.set_global(Shared(Rc::downgrade(&shared)));
            shared
        });
        Self {
            shared,
            own: Layouts::default(),
        }
    }

    /// The tabs of a workspace as the user left them, or none.
    pub(crate) fn tabs(&mut self, workspace: &WorkspaceKey) -> Tabs {
        let tabs = self.shared.borrow_mut().tabs(workspace);
        self.own.keep(&tabs, 0);
        tabs
    }

    /// What is beside a workspace as the user left it.
    pub(crate) fn explorer(&mut self, workspace: &WorkspaceKey) -> Explorer {
        let explorer = self.shared.borrow().explorer(workspace);
        self.own.keep_explorer(workspace, &explorer, 0);
        explorer
    }

    /// Takes over what this window has. `now` is in milliseconds since 1970.
    pub(crate) fn keep<'a>(
        &mut self,
        all: impl Iterator<Item = &'a Tabs>,
        explorers: impl Iterator<Item = (&'a WorkspaceKey, &'a Explorer)>,
        now: i64,
        cx: &App,
    ) {
        let mut shared = self.shared.borrow_mut();
        let mut has_news = false;
        for tabs in all {
            // What another window did since then must stay if nothing happened here.
            has_news |= self.own.keep(tabs, now) && shared.keep(tabs, now);
        }
        for (key, explorer) in explorers {
            has_news |= self.own.keep_explorer(key, explorer, now)
                && shared.keep_explorer(key, explorer, now);
        }
        if has_news {
            storage(cx).write(Layouts::NAME, &shared.text());
        }
    }
}
