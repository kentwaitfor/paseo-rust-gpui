//! What the interface can't find out by itself about the device it runs on.

use std::rc::Rc;

use crate::pointer::Pointer;
use crate::shortcut::Keyboard;
use crate::storage::{Memory, Storage};

#[derive(Clone)]
pub struct Device {
    pub keyboard: Keyboard,
    pub pointer: Pointer,
    pub storage: Rc<dyn Storage>,
}

impl Device {
    /// This one, but it forgets everything at the end.
    pub fn forgetful() -> Self {
        Self {
            keyboard: Keyboard::NATIVE,
            pointer: Pointer::NATIVE,
            storage: Rc::new(Memory::default()),
        }
    }
}
