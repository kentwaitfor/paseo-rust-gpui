//! What people wrote, with the answers under what they answer.

use std::collections::{HashMap, HashSet};

use crate::message::{Message, Place};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Single(Message),
    Thread(Thread),
    /// A review with what it says about lines of files.
    Review {
        review: Message,
        threads: Vec<Thread>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thread {
    pub id: String,
    /// What began it.
    pub root: Message,
    pub replies: Vec<Message>,
}

impl Thread {
    fn new(id: &str, root: Message) -> Self {
        Self {
            id: format!("thread:{id}"),
            root,
            replies: vec![],
        }
    }

    pub fn messages(&self) -> impl Iterator<Item = &Message> {
        std::iter::once(&self.root).chain(&self.replies)
    }

    /// `None` if it is about the whole pull request.
    pub fn place(&self) -> Option<&Place> {
        self.root.place()
    }

    /// Not every host tells.
    pub fn is_resolved(&self) -> Option<bool> {
        let of_place = self.place().and_then(|place| place.is_resolved);
        of_place.or_else(|| self.root.comment()?.is_resolved)
    }

    pub fn is_outdated(&self) -> bool {
        self.place().and_then(|place| place.is_outdated) == Some(true)
    }

    pub(crate) fn is_folded_at_first(&self) -> bool {
        self.is_resolved() == Some(true) || self.is_outdated()
    }
}

impl Entry {
    pub fn id(&self) -> &str {
        match self {
            Self::Single(message)
            | Self::Review {
                review: message, ..
            } => &message.id,
            Self::Thread(thread) => &thread.id,
        }
    }

    /// Nobody has to see it any more.
    pub(crate) fn is_folded_at_first(&self) -> bool {
        match self {
            Self::Single(message) => message.place().is_some_and(|place| {
                place.is_resolved == Some(true) || place.is_outdated == Some(true)
            }),
            Self::Thread(thread) => thread.is_folded_at_first(),
            Self::Review { .. } => false,
        }
    }
}

/// Each thread is where its first message was, or with the review that it was sent with.
pub fn entries(messages: &[Message]) -> Vec<Entry> {
    let mut entries: Vec<Entry> = vec![];
    let mut threads = HashMap::new();
    for message in messages {
        let comment = message.comment();
        let thread = comment.and_then(|comment| {
            let of_place = || comment.place.as_ref()?.thread.as_ref();
            comment.thread.as_ref().or_else(of_place)
        });
        let Some(id) = thread.filter(|id| !id.is_empty()) else {
            entries.push(Entry::Single(message.clone()));
            continue;
        };
        let place = *threads.entry(id).or_insert(entries.len());
        match entries.get_mut(place) {
            Some(Entry::Thread(thread)) => thread.replies.push(message.clone()),
            _ => entries.push(Entry::Thread(Thread::new(id, message.clone()))),
        }
    }
    under_reviews(entries)
}

fn under_reviews(entries: Vec<Entry>) -> Vec<Entry> {
    let reviews: HashSet<String> = entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Single(message) if message.verdict().is_some() => Some(message.id.clone()),
            _ => None,
        })
        .collect();
    let mut threads: HashMap<String, Vec<Thread>> = HashMap::new();
    let mut others = vec![];
    for entry in entries {
        match entry {
            Entry::Thread(thread) => {
                let review = thread.root.comment().and_then(|one| one.review.clone());
                match review.filter(|id| !id.is_empty() && reviews.contains(id)) {
                    Some(review) => threads.entry(review).or_default().push(thread),
                    None => others.push(Entry::Thread(thread)),
                }
            }
            other => others.push(other),
        }
    }
    let nest = |entry| match entry {
        Entry::Single(review) if review.verdict().is_some() => match threads.get(&review.id) {
            Some(threads) => Entry::Review {
                review,
                threads: threads.clone(),
            },
            None => Entry::Single(review),
        },
        other => other,
    };
    others.into_iter().map(nest).collect()
}
