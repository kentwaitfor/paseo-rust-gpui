//! The shortcuts as they are now. The app has them once, for all that shows, changes or runs them.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gpui::{App, AppContext, Entity, Global};
use paseo_shortcuts::{CHANGES, Changes, Id, Keys, Shortcuts};

use crate::storage::{Storage, storage};

#[derive(Clone)]
pub struct ShortcutStore {
    shortcuts: Entity<Shortcuts>,
    storage: Rc<dyn Storage>,
    recording: Rc<RefCell<Weak<()>>>,
}

impl Global for ShortcutStore {}

/// While somebody has this, keys are chosen for a shortcut and run none.
#[must_use = "it ends when this goes away"]
pub struct Recording(#[expect(dead_code, reason = "it only has to be there")] Rc<()>);

/// Reads what the person changed. It needs the storage of the app.
pub(crate) fn init(cx: &mut App) {
    let storage = storage(cx);
    let changes = storage.read(CHANGES);
    let changes = changes.map_or_else(Changes::default, |kept| Changes::read(&kept));
    let shortcuts = cx.new(|_| Shortcuts::new(changes));
    cx.set_global(ShortcutStore {
        shortcuts,
        storage,
        recording: Rc::default(),
    });
}

impl ShortcutStore {
    pub fn of(cx: &App) -> Self {
        cx.global::<Self>().clone()
    }

    /// It tells its observers about each change.
    pub const fn shortcuts(&self) -> &Entity<Shortcuts> {
        &self.shortcuts
    }

    /// Starts to wait for new keys. Until it ends, no shortcut should run.
    pub fn record(&self) -> Recording {
        let recording = Rc::new(());
        *self.recording.borrow_mut() = Rc::downgrade(&recording);
        Recording(recording)
    }

    pub fn is_recording(&self) -> bool {
        self.recording.borrow().strong_count() > 0
    }

    pub fn choose(&self, id: Id, keys: &Keys, cx: &mut App) {
        self.change(|changes| changes.choose(id, keys.as_str()), cx);
    }

    /// The shortcut has no keys any more.
    pub fn take_away(&self, id: Id, cx: &mut App) {
        self.change(|changes| changes.take_away(id), cx);
    }

    /// The shortcut has the keys that it came with.
    pub fn put_back(&self, id: Id, cx: &mut App) {
        self.change(|changes| changes.put_back(id), cx);
    }

    pub fn put_all_back(&self, cx: &mut App) {
        self.change(|changes| *changes = Changes::default(), cx);
    }

    fn change(&self, change: impl FnOnce(&mut Changes), cx: &mut App) {
        self.shortcuts.update(cx, |shortcuts, cx| {
            let mut changes = shortcuts.changes().clone();
            change(&mut changes);
            self.storage.write(CHANGES, &changes.written());
            shortcuts.change(changes);
            cx.notify();
        });
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use paseo_shortcuts::Action;

    use super::*;
    use crate::storage::{Kept, Memory};

    /// Starts the app with what was kept.
    fn started(storage: &Rc<Memory>, cx: &mut TestAppContext) -> ShortcutStore {
        let storage = storage.clone();
        cx.update(|cx| {
            cx.set_global(Kept(storage));
            init(cx);
            ShortcutStore::of(cx)
        })
    }

    /// The first shortcut of an action, and its keys.
    fn first(store: &ShortcutStore, cx: &TestAppContext) -> (Id, Option<String>) {
        store.shortcuts().read_with(cx, |shortcuts, _| {
            let mut all = shortcuts.all().iter();
            let first = all.find(|shortcut| shortcut.action == Action::ToggleSettings);
            let first = first.expect("it has a shortcut");
            let keys = first.keys.as_ref();
            (first.id, keys.map(|keys| keys.as_str().to_owned()))
        })
    }

    #[gpui::test]
    fn what_the_person_changes_is_there_after_the_next_start(cx: &mut TestAppContext) {
        let storage = Rc::new(Memory::default());
        let store = started(&storage, cx);
        let (id, own) = first(&store, cx);
        let keys = Keys::read("Ctrl+Alt+K").expect("keys");
        cx.update(|cx| store.choose(id, &keys, cx));
        let store = started(&storage, cx);
        assert_eq!(first(&store, cx).1.as_deref(), Some("Ctrl+Alt+K"));
        cx.update(|cx| store.take_away(id, cx));
        let store = started(&storage, cx);
        assert_eq!(first(&store, cx).1, None);
        cx.update(|cx| store.put_back(id, cx));
        assert_eq!(first(&store, cx).1, own);
    }

    #[gpui::test]
    fn all_changes_go_at_once(cx: &mut TestAppContext) {
        let storage = Rc::new(Memory::default());
        let store = started(&storage, cx);
        let (id, own) = first(&store, cx);
        cx.update(|cx| {
            store.take_away(id, cx);
            store.put_all_back(cx);
        });
        assert_eq!(first(&store, cx).1, own);
        let store = started(&storage, cx);
        let is_empty = |shortcuts: &Shortcuts, _: &App| shortcuts.changes().is_empty();
        assert!(store.shortcuts().read_with(cx, is_empty));
    }

    #[gpui::test]
    fn recording_ends_with_whoever_records(cx: &mut TestAppContext) {
        let store = started(&Rc::default(), cx);
        assert!(!store.is_recording());
        let recording = store.record();
        assert!(cx.update(|cx| ShortcutStore::of(cx).is_recording()));
        // Another row takes over.
        let other = store.record();
        drop(recording);
        assert!(store.is_recording());
        drop(other);
        assert!(!store.is_recording());
    }
}
