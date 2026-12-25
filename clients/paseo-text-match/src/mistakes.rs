//! Finds words that somebody wrote with mistakes.

use std::ops::ControlFlow;

use crate::{Fit, Found, is_in_word};

/// What is forgiven in a word.
#[derive(Debug, Clone, Copy)]
enum Forgiven {
    /// In a short word, another letter often makes another word. Two that changed places don't.
    ChangedPlaces,
    Mistakes(usize),
}

impl Forgiven {
    const fn of(length: usize) -> Option<Self> {
        match length {
            0..=3 => None,
            4 => Some(Self::ChangedPlaces),
            5..=7 => Some(Self::Mistakes(1)),
            _ => Some(Self::Mistakes(2)),
        }
    }
}

pub(crate) fn find(wanted: &[u16], text: &[u16]) -> Option<Found> {
    let forgiven = Forgiven::of(wanted.len())?;
    let most = match forgiven {
        Forgiven::ChangedPlaces => 1,
        Forgiven::Mistakes(most) => most,
    };
    let found = words(text).filter_map(|(at, word)| {
        // Somebody may have typed only the start of it.
        let starts = [word.len(), wanted.len(), wanted.len() + most];
        let starts = starts.map(|length| &word[..length.min(word.len())]);
        let mistakes = starts.iter().filter_map(|start| match forgiven {
            Forgiven::ChangedPlaces => changed_places(wanted, start).then_some(1),
            Forgiven::Mistakes(most) => mistakes(wanted, start, most),
        });
        Some(Found {
            fit: Fit::Mistaken,
            at,
            spread: mistakes.min()?,
        })
    });
    found.min()
}

fn words(text: &[u16]) -> impl Iterator<Item = (usize, &[u16])> {
    let mut at = 0;
    let parts = text.split(|unit| !is_in_word(*unit)).map(move |word| {
        let start = at;
        at += word.len() + 1;
        (start, word)
    });
    parts.filter(|(_, word)| !word.is_empty())
}

/// Whether two letters beside each other are the only difference.
fn changed_places(wanted: &[u16], word: &[u16]) -> bool {
    if wanted.len() != word.len() {
        return false;
    }
    let same = wanted.iter().zip(word).take_while(|(a, b)| a == b).count();
    match (&wanted[same..], &word[same..]) {
        ([a, b, rest @ ..], [c, d, other @ ..]) => (a, b, rest) == (d, c, other),
        _ => false,
    }
}

/// How many letters are missing, too many, wrong, or in each other's place. `None` if there are
/// more than `most`.
fn mistakes(wanted: &[u16], word: &[u16], most: usize) -> Option<usize> {
    if wanted.len().abs_diff(word.len()) > most {
        return None;
    }
    let first: Vec<usize> = (0..=word.len()).collect();
    let rows = (0..wanted.len()).try_fold((vec![], first), |(before, last), row| {
        let mut own = vec![row + 1];
        for column in 0..word.len() {
            let wrong = usize::from(wanted[row] != word[column]);
            let mut least = (own[column] + 1)
                .min(last[column + 1] + 1)
                .min(last[column] + wrong);
            if row > 0
                && column > 0
                && wanted[row] == word[column - 1]
                && wanted[row - 1] == word[column]
            {
                least = least.min(before[column - 1] + 1);
            }
            own.push(least);
        }
        match own.iter().min() {
            Some(least) if *least <= most => ControlFlow::Continue((last, own)),
            _ => ControlFlow::Break(()),
        }
    });
    let ControlFlow::Continue((_, last)) = rows else {
        return None;
    };
    last.last().copied().filter(|count| *count <= most)
}
