//! A system for tests. It shows nothing and remembers everything.

use std::num::NonZeroUsize;

use crate::board::{NoticeId, Permission, Shown, System};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeSystem {
    pub permission: Permission,
    pub has_window: bool,
    pub asked: usize,
    pub shown: Vec<(NoticeId, Shown)>,
    pub brought_to_front: usize,
    /// Each number that came onto the icon.
    pub numbers: Vec<Option<NonZeroUsize>>,
}

impl FakeSystem {
    pub const fn new(permission: Permission) -> Self {
        Self {
            permission,
            has_window: true,
            asked: 0,
            shown: Vec::new(),
            brought_to_front: 0,
            numbers: Vec::new(),
        }
    }
}

impl System for FakeSystem {
    fn permission(&self) -> Permission {
        self.permission
    }

    fn ask(&mut self) {
        self.asked += 1;
    }

    fn show(&mut self, id: NoticeId, notice: Shown) {
        self.shown.push((id, notice));
    }

    fn bring_to_front(&mut self) -> bool {
        self.brought_to_front += usize::from(self.has_window);
        self.has_window
    }

    fn count(&mut self, number: Option<NonZeroUsize>) {
        self.numbers.push(number);
    }
}
