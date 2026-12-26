//! Files of the whole workspace that fit a text.

use crate::entry::{Kind, Preferences};
use crate::path::is_hidden;
use crate::{DISCONNECTED, Link};

/// Something that the daemon found, best first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub path: String,
    pub kind: Kind,
}

impl Found {
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// The folder that it is in. It is empty for the workspace.
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(folder, _)| folder)
    }
}

/// What is shown in place of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Matches<'a> {
    Loading,
    Empty,
    Failed(&'a str),
    Found(Vec<&'a Found>),
}

/// How many the daemon is asked for.
pub const MOST: usize = 100;

#[derive(Debug, Default)]
pub struct Search {
    link: Link,
    /// Without spaces around it.
    text: String,
    asked: String,
    is_running: bool,
    /// What was found last, and for which text.
    found: Option<(String, Vec<Found>)>,
    problem: Option<String>,
}

impl Search {
    /// Nothing is searched while the text is empty.
    pub fn is_on(&self) -> bool {
        !self.text.is_empty()
    }

    /// Whether the text is another one now. Then [`Self::ask`] shall follow, at once if it is the
    /// first one, or else after a moment.
    pub fn set_text(&mut self, text: &str) -> Option<bool> {
        let text = text.trim();
        if self.text == text {
            return None;
        }
        let is_first = self.text.is_empty();
        if text.is_empty() {
            let link = self.link;
            *self = Self {
                link,
                ..Self::default()
            };
        } else {
            text.clone_into(&mut self.text);
        }
        Some(is_first)
    }

    /// The text that the daemon has to be asked for now.
    pub fn ask(&mut self) -> Option<String> {
        if self.asked != self.text {
            self.asked.clone_from(&self.text);
            self.problem = None;
            self.is_running = false;
            return self.again();
        }
        None
    }

    /// Searches for the same once more.
    pub fn again(&mut self) -> Option<String> {
        let can_ask = self.link == Link::Online && !self.asked.is_empty();
        self.is_running |= can_ask;
        can_ask.then(|| self.asked.clone())
    }

    /// It has to be asked again if this returns a text.
    pub fn tell_link(&mut self, link: Link) -> Option<String> {
        let is_back = self.link != Link::Online && link == Link::Online;
        self.link = link;
        is_back.then(|| self.again()).flatten()
    }

    /// The answer for a text. It is ignored if another one was asked for meanwhile.
    pub fn tell(&mut self, text: &str, found: Result<Vec<Found>, String>) {
        if self.asked != text || text.is_empty() {
            return;
        }
        self.is_running = false;
        match found {
            Ok(found) => {
                self.found = Some((text.to_owned(), found));
                self.problem = None;
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Earlier matches stay until there are others.
    pub fn matches(&self, preferences: Preferences) -> Matches<'_> {
        let problem = self.problem.as_deref().filter(|_| self.asked == self.text);
        let problem = problem.or_else(|| (self.link == Link::Offline).then_some(DISCONNECTED));
        if let Some(problem) = problem
            && !self.is_running
        {
            return Matches::Failed(problem);
        }
        let (text, found) = match &self.found {
            Some((text, found)) => (Some(text), found.as_slice()),
            None => (None, [].as_slice()),
        };
        let seen = found.iter();
        let seen = seen.filter(|own| preferences.shows_hidden || !is_hidden(&own.path));
        let seen: Vec<_> = seen.collect();
        if !seen.is_empty() {
            Matches::Found(seen)
        } else if text == Some(&self.text) {
            Matches::Empty
        } else {
            Matches::Loading
        }
    }
}
