//! Fonts and their sizes.

use std::marker::PhantomData;

use serde_json::Value;

use crate::number::{trim, whole};

/// The name of a font or a list of them, or nothing for Paseo's own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FontFamily(String);

impl FontFamily {
    const MOST: usize = 200;

    /// Refuses what would break the rules around it on a web page.
    pub fn new(text: &str) -> Option<Self> {
        let text = trim(text);
        let is_short = text.encode_utf16().count() <= Self::MOST;
        let breaks = |letter: char| ";{}<>".contains(letter) || letter <= '\u{1f}';
        (is_short && !text.contains(breaks) && is_finished(text)).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The families in it, in the order in which a web page tries them.
    pub fn names(&self) -> Vec<String> {
        let (mut names, mut name, mut quote) = (vec![], String::new(), None);
        let mut letters = self.0.chars();
        while let Some(letter) = letters.next() {
            match (letter, quote) {
                ('\\', _) => name.extend(letters.next()),
                (_, Some(open)) if letter == open => quote = None,
                ('\'' | '"', None) => quote = Some(letter),
                (',', None) => names.push(std::mem::take(&mut name)),
                _ => name.push(letter),
            }
        }
        names.push(name);
        let names = names.iter().map(|name| trim(name).to_owned());
        names.filter(|name| !name.is_empty()).collect()
    }
}

/// Whether every quote is closed, and no bracket or comment stands outside of one.
fn is_finished(text: &str) -> bool {
    let mut quote = None;
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match (letter, quote) {
            ('\\', _) => {
                if letters.next().is_none() {
                    return false;
                }
            }
            (_, Some(open)) => {
                if letter == open {
                    quote = None;
                }
            }
            ('\'' | '"', None) => quote = Some(letter),
            ('(' | ')' | '[' | ']' | '/' | '*', None) => return false,
            _ => {}
        }
    }
    quote.is_none()
}

/// What a size is for.
pub trait SizeOf {
    const LEAST: u32;
    const MOST: u32;
}

/// The size of a font in pixels, inside the bounds of what it is for.
#[derive(Debug)]
pub struct FontSize<For>(u32, PhantomData<For>);

impl<For> Clone for FontSize<For> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<For> Copy for FontSize<For> {}

impl<For> PartialEq for FontSize<For> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<For> Eq for FontSize<For> {}

impl<For: SizeOf> FontSize<For> {
    /// The nearest size that is allowed.
    pub fn nearest(size: u32) -> Self {
        Self(size.clamp(For::LEAST, For::MOST), PhantomData)
    }

    /// Paseo does not check a size that it takes over from an older setting.
    pub(crate) const fn unbounded(size: u32) -> Self {
        Self(size, PhantomData)
    }

    /// What somebody typed, or nothing if it is no number.
    pub fn typed(text: &str) -> Option<Self> {
        Self::read(&Value::from(text))
    }

    pub(crate) fn read(value: &Value) -> Option<Self> {
        whole(value, For::LEAST, For::MOST).map(Self::nearest)
    }

    pub const fn pixels(self) -> u32 {
        self.0
    }
}
