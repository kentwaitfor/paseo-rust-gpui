//! When turns ended and how long they took.

use std::time::Duration;

use paseo_client::chat::Time;

use crate::item::Item;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    pub ended: Time,
    /// `None` if the turn has no prompt.
    pub took: Option<Duration>,
}

/// For each item, the timing of its turn. Prompts have none, and neither has a turn that runs.
pub(crate) fn time(items: &[Item], is_active: bool) -> Vec<Option<Timing>> {
    let mut timings = vec![None; items.len()];
    let mut start = 0;
    for end in 1..=items.len() {
        let is_last = end == items.len();
        if !is_last && items[end - 1].goes_on_with(&items[end]) {
            continue;
        }
        let turn = &items[start..end];
        if !(is_last && is_active) {
            let ended = turn[turn.len() - 1].time();
            let started = turn[0].starts_turn().then(|| turn[0].time());
            let timing = Timing {
                ended,
                took: started.map(|started| {
                    let millis = ended.0.saturating_sub(started.0);
                    Duration::from_millis(millis.try_into().unwrap_or_default())
                }),
            };
            for (item, own) in turn.iter().zip(&mut timings[start..end]) {
                *own = (!item.starts_turn()).then_some(timing);
            }
        }
        start = end;
    }
    timings
}
