//! The names of interface elements, by which tests find them.
//!
//! They are Paseo's test IDs, so that its interface tests can find the same things here.

use gpui::{InteractiveElement, SharedString, Stateful};

/// The name of an element.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Name(SharedString);

impl Name {
    pub const fn new(name: &'static str) -> Self {
        Self(SharedString::new_static(name))
    }

    /// The name of one of several alike, such as a row of a list.
    pub fn of(kind: &str, id: impl std::fmt::Display) -> Self {
        Self(format!("{kind}-{id}").into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[cfg(feature = "driver")]
    pub(crate) fn shared(&self) -> SharedString {
        self.0.clone()
    }
}

pub const STARTUP_SPLASH: Name = Name::new("startup-splash");

/// Gives an element its name.
pub trait Named: InteractiveElement {
    fn named(self, name: Name) -> Stateful<Self> {
        self.debug_selector(|| name.0.to_string()).id(name.0)
    }
}

impl<E: InteractiveElement> Named for E {}
