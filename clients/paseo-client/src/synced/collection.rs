//! The items of a list, and how changes apply to it.

use std::collections::HashMap;

use super::Resource;

/// An item, with the number of the change that made it so.
#[derive(Debug, Clone, PartialEq)]
pub struct Numbered<T> {
    pub seq: i64,
    pub value: T,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub id: String,
    pub seq: i64,
}

/// A whole list.
#[derive(Debug, Clone)]
pub struct Snapshot<R: Resource> {
    pub items: Vec<Numbered<R::Item>>,
    pub about: R::About,
}

#[derive(Debug, Clone)]
pub struct Changes<R: Resource> {
    pub upserts: Vec<Numbered<R::Item>>,
    pub removals: Vec<Removed>,
    /// Only if it changed.
    pub about: Option<R::About>,
}

#[derive(Debug)]
pub struct Collection<R: Resource> {
    items: Vec<R::Item>,
    about: R::About,
    /// The last change to each item, also to those that are gone.
    changed: HashMap<String, i64>,
}

impl<R: Resource> Clone for Collection<R> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            about: self.about.clone(),
            changed: self.changed.clone(),
        }
    }
}

impl<R: Resource> PartialEq for Collection<R> {
    /// Whether they look the same.
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items && self.about == other.about
    }
}

impl<R: Resource> Collection<R> {
    pub fn empty(about: R::About) -> Self {
        Self {
            items: vec![],
            about,
            changed: HashMap::new(),
        }
    }

    /// If the daemon sends an item twice, the last one counts.
    pub fn new(snapshot: Snapshot<R>) -> Self {
        let mut collection = Self::empty(snapshot.about);
        for Numbered { seq, value } in snapshot.items {
            collection.changed.insert(R::id(&value).to_owned(), seq);
            collection.put(value);
        }
        collection.sort();
        collection
    }

    /// In the order of the resource.
    pub fn items(&self) -> &[R::Item] {
        &self.items
    }

    pub fn get(&self, id: &str) -> Option<&R::Item> {
        self.items.iter().find(|item| R::id(item) == id)
    }

    pub fn about(&self) -> &R::About {
        &self.about
    }

    /// The same list with other items or another word about itself, for what the user sees before
    /// the daemon agrees.
    #[must_use]
    pub fn with(mut self, edit: impl FnOnce(&mut Vec<R::Item>, &mut R::About)) -> Self {
        edit(&mut self.items, &mut self.about);
        self.sort();
        self
    }

    /// Applies changes. One that is older than what is known of its item does nothing, so the same
    /// changes can come twice.
    pub fn apply(&mut self, changes: Changes<R>) {
        for Removed { id, seq } in changes.removals {
            if self.is_newer(&id, seq) {
                self.items.retain(|item| R::id(item) != id);
                self.changed.insert(id, seq);
            }
        }
        for Numbered { seq, value } in changes.upserts {
            if self.is_newer(R::id(&value), seq) {
                self.changed.insert(R::id(&value).to_owned(), seq);
                self.put(value);
            }
        }
        if let Some(about) = changes.about {
            self.about = about;
        }
        self.sort();
    }

    fn is_newer(&self, id: &str, seq: i64) -> bool {
        seq > self.changed.get(id).copied().unwrap_or(0)
    }

    fn put(&mut self, value: R::Item) {
        match self
            .items
            .iter_mut()
            .find(|item| R::id(item) == R::id(&value))
        {
            Some(item) => *item = value,
            None => self.items.push(value),
        }
    }

    fn sort(&mut self) {
        self.items.sort_by(R::order);
    }
}
