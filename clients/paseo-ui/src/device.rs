//! What the interface can't find out by itself about the device it runs on.

use std::rc::Rc;

use gpui::{App, Global};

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

/// Whether this is the app for phones. It can open the keyboard and read the clipboard by itself. A
/// web page can't.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneApp(pub bool);

impl Global for PhoneApp {}

impl PhoneApp {
    pub const NATIVE: Self = Self(cfg!(target_os = "ios"));

    /// Tests may say something else about this device.
    pub fn is_here(cx: &App) -> bool {
        cx.try_global().copied().unwrap_or(Self::NATIVE).0
    }
}
