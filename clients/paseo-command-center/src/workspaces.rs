//! Which workspaces fit what was typed, with the best first.

use std::cmp::{Ordering, Reverse};
use std::rc::Rc;

use paseo_text_match::{Closeness, Leniency, Search, Text};

use crate::score::{Score, score};
use crate::{App, Hit, Workspace};

/// The number in `42`, `#42`, `!42`, `pr 42` or `MR!42`.
fn change_request(typed: &str) -> Option<u64> {
    let typed = typed.trim();
    let start = typed.get(..2).unwrap_or_default().to_ascii_lowercase();
    let rest = match &*start {
        "pr" | "mr" => typed[2..].trim_start(),
        _ => typed,
    };
    let digits = rest.strip_prefix(['#', '!']).unwrap_or(rest);
    if !digits.bytes().all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    // The original counts no further.
    digits.parse().ok().filter(|number| *number < 1 << 53)
}

/// How well one of the ways to find a workspace fits.
type Fitting = (Closeness, Score);

struct Found<T: App> {
    hit: Hit<T>,
    by_number: bool,
    fitting: Option<Fitting>,
}

fn fitting(search: &Search, texts: &[&str]) -> Option<Fitting> {
    let score = score(search, texts.iter().copied(), [])?;
    let texts: Vec<_> = texts.iter().map(|text| Text::new(text)).collect();
    Some((search.closeness(&texts, Leniency::SCATTERED)?, score))
}

fn find<T: App>(
    workspace: &Rc<Workspace<T>>,
    search: &Search,
    number: Option<u64>,
) -> Option<Found<T>> {
    let texts = [&*workspace.title, &*workspace.subtitle];
    let by_number = number.is_some() && workspace.change_request == number;
    let own = fitting(search, &texts);
    let found = |through, fitting| Found {
        hit: Hit {
            workspace: workspace.clone(),
            through,
        },
        by_number,
        fitting,
    };
    if !by_number {
        let agents = workspace.agents.iter();
        let agents = agents.filter_map(|agent| {
            let [title, subtitle] = texts;
            Some((agent, fitting(search, &[title, subtitle, &agent.title])?))
        });
        // The first one of the best, which is the latest.
        let best = agents.min_by_key(|(_, fitting)| *fitting);
        if let Some((agent, fitting)) = best
            && own.is_none_or(|own| fitting.0 < own.0)
        {
            return Some(found(Some(agent.clone()), Some(fitting)));
        }
    }
    (by_number || own.is_some()).then(|| found(None, own))
}

fn compare<T: App>(
    a: &Found<T>,
    b: &Found<T>,
    latest: impl Fn(&Workspace<T>, &Workspace<T>) -> Ordering,
) -> Ordering {
    let closeness = match (a.fitting, b.fitting) {
        (Some(a), Some(b)) => a.0.cmp(&b.0),
        _ => Ordering::Equal,
    };
    let through = || a.hit.through.is_some().cmp(&b.hit.through.is_some());
    let latest = || latest(&a.hit.workspace, &b.hit.workspace);
    closeness.then_with(through).then_with(latest)
}

/// `visits` are the workspaces that this device showed, with the latest first.
pub fn rank<T: App>(
    workspaces: impl IntoIterator<Item = Rc<Workspace<T>>>,
    typed: &str,
    visits: &[T::Key],
) -> Vec<Hit<T>> {
    let visit = |workspace: &Workspace<T>| {
        let place = visits.iter().rposition(|key| *key == workspace.key);
        place.unwrap_or(usize::MAX)
    };
    let key = |workspace: &Workspace<T>| {
        let active_at = workspace.active_at.unwrap_or_default();
        (visit(workspace), Reverse(active_at))
    };
    let search = Search::new(typed);
    if search.is_empty() {
        let mut all: Vec<_> = workspaces.into_iter().collect();
        all.sort_by_cached_key(|workspace| key(workspace));
        return all.iter().map(Workspace::itself).collect();
    }
    let latest = |a: &Workspace<T>, b: &Workspace<T>| key(a).cmp(&key(b));
    let number = change_request(typed);
    let found = workspaces.into_iter();
    let found = found.filter_map(|workspace| find(&workspace, &search, number));
    let (by_number, mut others): (Vec<_>, Vec<_>) = found.partition(|found| found.by_number);
    others.sort_by(|a, b| compare(a, b, latest));
    // The original's comparison is not an order here: its circles have no first one. The usual sort
    // can refuse that.
    let mut sorted: Vec<Found<T>> = vec![];
    for one in by_number {
        let before = |other: &Found<T>| compare(&one, other, latest).is_lt();
        let at = sorted.iter().position(before).unwrap_or(sorted.len());
        sorted.insert(at, one);
    }
    sorted
        .into_iter()
        .chain(others)
        .map(|found| found.hit)
        .collect()
}
