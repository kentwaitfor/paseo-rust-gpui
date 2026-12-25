//! The shortest way from one list to another.
//!
//! There can be several that are equally short. This finds the same one as the library `diff`, whose way of doing it is
//! the one of Eugene W. Myers, "An O(ND) Difference Algorithm and Its Variations".

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    None,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub change: Change,
    /// In the old list if it was removed, and otherwise in the new one.
    pub range: Range<usize>,
}

/// Some steps of the same kind, and those before them.
#[derive(Debug, Clone, Copy)]
struct Steps {
    change: Change,
    count: usize,
    before: Option<usize>,
}

/// How far a way has come in the old list. How far it is in the new one follows from its diagonal.
#[derive(Debug, Clone, Copy)]
struct Way {
    old: usize,
    last: Option<usize>,
}

struct Search<'a, T> {
    old: &'a [T],
    new: &'a [T],
    /// The steps of all ways. Ways share those that they have in common.
    steps: Vec<Steps>,
}

/// Finds the parts of both lists, or nothing if more than `most` things changed.
pub fn changes<T: PartialEq>(old: &[T], new: &[T], most: usize) -> Option<Vec<Part>> {
    let mut search = Search {
        old,
        new,
        steps: Vec::new(),
    };
    let start = Way { old: 0, last: None };
    let start = match search.follow(start, 0) {
        Found::End(last) => return Some(search.parts(last)),
        Found::Way(way) => way,
    };
    let most = most.min(old.len() + new.len());
    // A diagonal says how much more of the old list is done than of the new one. All of them are in one list.
    let middle = most as isize + 1;
    let mut ways: Vec<Option<Way>> = vec![None; 2 * middle as usize + 1];
    let at = |diagonal: isize| (diagonal + middle) as usize;
    ways[at(0)] = Some(start);
    // Beyond these, ways have come to the end of one of the lists.
    let (mut lowest, mut highest) = (isize::MIN, isize::MAX);
    for length in 1..=most as isize {
        let mut diagonal = lowest.max(-length);
        while diagonal <= highest.min(length) {
            let removing = ways[at(diagonal - 1)].take();
            let adding = ways[at(diagonal + 1)];
            let removing = removing.filter(|way| way.old < old.len());
            let adding = adding.filter(|way| {
                let done = way.old as isize - diagonal - 1;
                (0..new.len() as isize).contains(&done)
            });
            let way = match (removing, adding) {
                (None, None) => {
                    ways[at(diagonal)] = None;
                    diagonal += 2;
                    continue;
                }
                (Some(removing), Some(adding)) if removing.old >= adding.old => {
                    search.step(removing, Change::Removed)
                }
                (_, Some(adding)) => search.step(adding, Change::Added),
                (Some(removing), None) => search.step(removing, Change::Removed),
            };
            match search.follow(way, diagonal) {
                Found::End(last) => return Some(search.parts(last)),
                Found::Way(way) => {
                    ways[at(diagonal)] = Some(way);
                    if way.old >= old.len() {
                        highest = highest.min(diagonal - 1);
                    }
                    if way.old as isize - diagonal >= new.len() as isize {
                        lowest = lowest.max(diagonal + 1);
                    }
                }
            }
            diagonal += 2;
        }
    }
    None
}

enum Found {
    Way(Way),
    /// Both lists are done.
    End(Option<usize>),
}

impl<T: PartialEq> Search<'_, T> {
    fn step(&mut self, way: Way, change: Change) -> Way {
        let last = way.last.map(|last| self.steps[last]);
        let steps = match last {
            Some(last) if last.change == change => Steps {
                count: last.count + 1,
                ..last
            },
            _ => Steps {
                change,
                count: 1,
                before: way.last,
            },
        };
        Way {
            old: way.old + usize::from(change == Change::Removed),
            last: Some(self.add(steps)),
        }
    }

    fn add(&mut self, steps: Steps) -> usize {
        self.steps.push(steps);
        self.steps.len() - 1
    }

    /// Goes on as long as both lists are the same.
    fn follow(&mut self, way: Way, diagonal: isize) -> Found {
        let new = (way.old as isize - diagonal) as usize;
        let rest = self.old[way.old..].iter().zip(&self.new[new..]);
        let count = rest.take_while(|(old, new)| old == new).count();
        let last = if count > 0 {
            Some(self.add(Steps {
                change: Change::None,
                count,
                before: way.last,
            }))
        } else {
            way.last
        };
        let old = way.old + count;
        if old >= self.old.len() && new + count >= self.new.len() {
            Found::End(last)
        } else {
            Found::Way(Way { old, last })
        }
    }

    fn parts(&self, last: Option<usize>) -> Vec<Part> {
        let mut steps: Vec<_> = std::iter::successors(last, |at| self.steps[*at].before)
            .map(|at| self.steps[at])
            .collect();
        steps.reverse();
        let (mut old, mut new) = (0, 0);
        steps
            .into_iter()
            .map(|Steps { change, count, .. }| {
                let start = if change == Change::Removed { old } else { new };
                if change != Change::Added {
                    old += count;
                }
                if change != Change::Removed {
                    new += count;
                }
                Part {
                    change,
                    range: start..start + count,
                }
            })
            .collect()
    }
}
