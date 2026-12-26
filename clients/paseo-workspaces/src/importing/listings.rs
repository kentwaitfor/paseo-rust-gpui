//! What the daemon listed so far. It stays when the sheet closes, so that it is there at once the
//! next time.

use std::collections::{BTreeMap, BTreeSet};

use paseo_client::chat::Time;

/// A session of a provider, by the names that both have.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionKey {
    pub provider: String,
    pub handle: String,
}

/// A session that somebody had with a provider outside of Paseo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub key: SessionKey,
    pub folder: String,
    pub title: Option<String>,
    pub first_prompt: Option<String>,
    pub last_prompt: Option<String>,
    pub last_activity: Time,
}

/// What to ask a daemon for. Each provider is asked by itself, so that a slow one holds up no other.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Question {
    /// Only sessions of this folder.
    pub folder: Option<String>,
    /// Only what has this in it, unless it is empty.
    pub text: String,
    pub limit: u32,
    pub provider: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub sessions: Vec<Session>,
    /// So many more are here as agents already.
    pub already_imported: u64,
    /// What the provider said went wrong. It can be empty.
    pub problem: Option<String>,
}

/// A question that the daemon was asked. Only the latest answer to each counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attempt(u64);

/// How many sessions of a provider to ask for. More pages mean a longer first one, because the order
/// changes all the time.
const PAGES: [u32; 4] = [FIRST_PAGE, 45, 90, 200];
pub(super) const FIRST_PAGE: u32 = 15;

/// The same limit if there is no longer page.
pub(super) fn next_page(limit: u32) -> u32 {
    let next = PAGES.into_iter().find(|page| *page > limit);
    next.unwrap_or(limit)
}

fn page_before(limit: u32) -> Option<u32> {
    PAGES.into_iter().rfind(|page| *page < limit)
}

#[derive(Debug, Clone, Default)]
struct Listing {
    found: Option<Found>,
    /// Why there was no answer the last time.
    failure: Option<String>,
    running: Option<Attempt>,
    /// Something has changed since.
    is_outdated: bool,
}

impl Listing {
    const fn is_fresh(&self) -> bool {
        self.found.is_some() && self.failure.is_none() && !self.is_outdated
    }
}

/// What is known of a question.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Known<'a> {
    pub found: Option<&'a Found>,
    pub failure: Option<&'a str>,
    pub is_running: bool,
    /// Nothing at all is known yet.
    pub is_pending: bool,
    /// It is the shorter page from before.
    pub is_shorter: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Listings {
    all: BTreeMap<Question, Listing>,
    /// Those that were wanted last.
    wanted: BTreeSet<Question>,
    attempts: u64,
}

impl Listings {
    /// Which of these to ask now. What is known and still counts is not asked again.
    pub fn want(&mut self, questions: Vec<Question>) -> Vec<(Question, Attempt)> {
        let asked: Vec<_> = questions
            .iter()
            .filter(|question| {
                let listing = self.all.get(*question);
                let is_known =
                    listing.is_some_and(|known| known.running.is_some() || known.is_fresh());
                !is_known && !self.wanted.contains(*question)
            })
            .cloned()
            .collect();
        self.wanted = questions.into_iter().collect();
        asked.into_iter().map(|one| self.ask(one)).collect()
    }

    /// Asks, also if the daemon has not answered the same yet.
    pub fn ask(&mut self, question: Question) -> (Question, Attempt) {
        self.attempts += 1;
        let attempt = Attempt(self.attempts);
        self.all.entry(question.clone()).or_default().running = Some(attempt);
        (question, attempt)
    }

    pub fn answer(&mut self, question: &Question, attempt: Attempt, answer: Result<Found, String>) {
        let Some(listing) = self.all.get_mut(question) else {
            return;
        };
        if listing.running != Some(attempt) {
            return;
        }
        listing.running = None;
        listing.is_outdated = false;
        match answer {
            Ok(found) => (listing.found, listing.failure) = (Some(found), None),
            // What was found before stays to see.
            Err(why) => listing.failure = Some(why),
        }
    }

    /// Nothing that was listed for this folder counts any more.
    pub fn outdate(&mut self, folder: Option<&str>) {
        for (question, listing) in &mut self.all {
            if question.folder.as_deref() == folder {
                listing.is_outdated = true;
            }
        }
    }

    pub fn known(&self, question: &Question) -> Known<'_> {
        let listing = self.all.get(question);
        let is_running = listing.is_some_and(|listing| listing.running.is_some());
        if let Some(listing) = listing
            && (listing.found.is_some() || listing.failure.is_some())
        {
            return Known {
                found: listing.found.as_ref(),
                failure: listing.failure.as_deref(),
                is_running,
                ..Known::default()
            };
        }
        let shorter = page_before(question.limit).and_then(|limit| {
            let shorter = Question {
                limit,
                ..question.clone()
            };
            self.all.get(&shorter)?.found.as_ref()
        });
        Known {
            found: shorter,
            failure: None,
            is_running,
            is_pending: shorter.is_none(),
            is_shorter: shorter.is_some(),
        }
    }
}
