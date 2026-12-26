use std::rc::Rc;

use crate::App;

/// An action or a choice that one finds in the command center.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry<T: App> {
    /// No other entry has it.
    pub id: String,
    pub group: Group,
    /// Its place in the group.
    pub rank: Rank,
    /// One also finds it by these, but behind all that one finds by what they show.
    pub keywords: Vec<String>,
    pub shown: Shown,
    pub look: Look,
    pub icon: Option<T::Icon>,
    pub task: Task<T>,
}

/// Entries that are listed together.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Group {
    pub rank: Rank,
    pub name: String,
}

/// The smaller one comes first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank(i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Always,
    /// Only the tab "Actions" shows it before that.
    WhenTyped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Action {
        /// The title of the group, if this is the first one of it in the list.
        section: Option<String>,
        title: String,
        subtitle: Option<String>,
        /// What is set now. One does not find it by this.
        value: Option<String>,
    },
    /// One of several values of something, such as "Mode › Plan".
    Choice { path: Vec<String>, chosen: bool },
}

/// What choosing an entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task<T: App> {
    Run(T::Action),
    Open(Rc<Sublist<T>>),
}

/// A list of its own inside the command center.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sublist<T: App> {
    pub name: SublistName,
    pub title: String,
    pub placeholder: String,
    /// In this order. Files are not here, because the host looks for them.
    pub entries: Vec<Rc<Entry<T>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SublistName {
    Files,
    Models,
    Profiles,
    Themes,
}

impl Rank {
    /// The original has ranks such as 6.5.
    pub const fn tenths(tenths: i32) -> Self {
        Self(tenths)
    }
}

impl From<i32> for Rank {
    fn from(rank: i32) -> Self {
        Self(rank * 10)
    }
}

impl<T: App> Entry<T> {
    pub fn opens(&self) -> Option<&Rc<Sublist<T>>> {
        match &self.task {
            Task::Open(list) => Some(list),
            Task::Run(_) => None,
        }
    }

    /// What people can read of it, and find it by.
    pub(crate) fn read(&self) -> Vec<&str> {
        match &self.look {
            Look::Action {
                title, subtitle, ..
            } => vec![title, subtitle.as_deref().unwrap_or_default()],
            Look::Choice { path, .. } => path.iter().map(String::as_str).collect(),
        }
    }
}

/// Puts the entries of all parts of the app in order, as [`View`](crate::View) wants them.
pub fn sort<T: App>(entries: &mut [Rc<Entry<T>>]) {
    entries.sort_by(|a, b| (&a.group, a.rank, &a.id).cmp(&(&b.group, b.rank, &b.id)));
}
