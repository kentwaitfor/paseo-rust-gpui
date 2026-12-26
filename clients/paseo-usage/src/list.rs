//! The reports of a host, as they come in.

use std::time::Duration;

use jiff::Timestamp;

use crate::report::{Outcome, Report, ReportId, Trouble};

/// How long a list counts as new.
pub const FRESH: Duration = Duration::from_secs(60);
const AGAIN: Duration = Duration::from_secs(5 * 60);
const AFTER_FAILURE: Duration = Duration::from_secs(60);

/// Which reports a host is asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Wanted {
    /// One of them, or else all.
    pub only: Option<ReportId>,
    /// Also if the host still knows it from before.
    pub is_forced: bool,
}

/// The one that was fetched later. What the user asked for can come while a list is still on its
/// way that was fetched before.
fn later(shown: Report, new: Report) -> Report {
    let is_older = match (shown.fetched_at, new.fetched_at) {
        (Some(shown_at), Some(new_at)) => {
            shown_at > new_at || (shown_at == new_at && shown.is_stale)
        }
        _ => false,
    };
    if is_older {
        shown
    } else if shown.knows_deferral {
        new.acknowledged()
    } else {
        new
    }
}

fn replace(reports: &mut [Report], new: Report) -> bool {
    let Some(shown) = reports.iter_mut().find(|own| own.id == new.id) else {
        return false;
    };
    *shown = later(shown.clone(), new);
    true
}

/// Takes one report of a list that is on its way.
pub fn take(reports: &mut Option<Vec<Report>>, new: Report) {
    let reports = reports.get_or_insert_default();
    if !replace(reports, new.clone()) {
        reports.push(new);
    }
}

/// Goes by a list that is complete. What is shown keeps its place, because the reports come in the
/// order in which their sources answered.
pub fn settle(shown: Option<Vec<Report>>, mut complete: Vec<Report>) -> Vec<Report> {
    let mut settled = vec![];
    for own in shown.into_iter().flatten() {
        if let Some(at) = complete.iter().position(|new| new.id == own.id) {
            settled.push(later(own, complete.remove(at)));
        }
    }
    settled.extend(complete);
    settled
}

/// Takes what the user asked for. Without an answer, the host does not know that account any more.
pub fn refreshed(reports: &mut Vec<Report>, id: &ReportId, new: Option<Report>) {
    match new {
        Some(new) => {
            replace(reports, new.acknowledged());
        }
        None => reports.retain(|own| own.id != *id),
    }
}

/// Takes a report that the host told by itself. One that is not in the list does not come into it.
pub fn pushed(reports: &mut [Report], mut new: Report) {
    if let Some(shown) = reports.iter().find(|own| own.id == new.id) {
        // It says nothing about whether the card is to see.
        new.is_on = shown.is_on.or(new.is_on);
        replace(reports, new);
    }
}

/// Asking again for the reports that were `tried` failed. Those that came since are not meant.
pub fn failed(reports: &mut [Report], tried: &[Report]) {
    for own in reports {
        let is_same = |old: &Report| old.id == own.id && old.fetched_at == own.fetched_at;
        if tried.iter().any(is_same) {
            own.is_stale = true;
        }
    }
}

/// How long until the host is asked again, if the last answer came at `updated_at`.
///
/// It goes on after a failure sooner, but leaves a source alone that wants that. A report that only
/// the user asks for does not count.
pub fn next_poll(reports: &[Report], updated_at: Option<Timestamp>, now: Timestamp) -> Duration {
    let mut has_failed = false;
    let mut retry_at: Option<Timestamp> = None;
    for own in reports.iter().filter(|own| !own.is_manual) {
        let waits_until = match &own.outcome {
            Outcome::Failed(Trouble::Error { retry_at, .. }) => {
                let until = retry_at.filter(|at| *at > now);
                has_failed |= until.is_none();
                until
            }
            Outcome::Available(_) => own.deferred_until.filter(|at| *at > now),
            Outcome::Failed(Trouble::Unavailable(_)) | Outcome::NotFetched => None,
        };
        retry_at = match (retry_at, waits_until) {
            (Some(one), Some(two)) => Some(one.min(two)),
            (one, two) => one.or(two),
        };
    }
    let until = |at: Timestamp| Duration::try_from(at.duration_since(now)).unwrap_or_default();
    let every = if has_failed { AFTER_FAILURE } else { AGAIN };
    let since = |at: Timestamp| Duration::try_from(now.duration_since(at)).unwrap_or_default();
    let usual = every.saturating_sub(updated_at.map(since).unwrap_or_default());
    let next = retry_at.map_or(usual, |at| usual.min(until(at)));
    next.max(Duration::from_secs(1))
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan;

    use super::*;
    use crate::report::{SourceId, Values};

    const NOW: Timestamp = Timestamp::UNIX_EPOCH;

    fn report(id: &str, minute: i64) -> Report {
        Report {
            id: ReportId(id.into()),
            source: SourceId(id.into()),
            source_label: id.into(),
            account: None,
            icon: None,
            fetched_at: Some(NOW + minute.minutes()),
            is_on: None,
            is_manual: false,
            outcome: Outcome::Available(Values::default()),
            successful_at: None,
            last_successful: None,
            deferred_until: None,
            login_errors: None,
            is_stale: false,
            knows_deferral: false,
        }
    }

    fn error(id: &str, retry_at: Option<Timestamp>) -> Report {
        Report {
            outcome: Outcome::Failed(Trouble::Error {
                error: "no".into(),
                retry_at,
            }),
            ..report(id, 0)
        }
    }

    fn seen(reports: &[Report]) -> Vec<(&str, i64)> {
        let minute = |own: &Report| own.fetched_at.unwrap().as_second() / 60;
        reports
            .iter()
            .map(|own| (own.id.0.as_str(), minute(own)))
            .collect()
    }

    #[test]
    fn a_complete_list_keeps_the_places_and_what_is_newer() {
        let mut shown = None;
        take(&mut shown, report("a", 1));
        take(&mut shown, report("gone", 1));
        take(&mut shown, report("b", 5));
        take(&mut shown, report("b", 2));
        let complete = vec![report("new", 3), report("b", 3), report("a", 3)];
        let settled = settle(shown, complete);
        assert_eq!(seen(&settled), [("a", 3), ("b", 5), ("new", 3)]);
    }

    #[test]
    fn what_the_user_asked_for_takes_its_place_or_is_gone() {
        let mut reports = vec![report("a", 1), report("b", 1)];
        refreshed(&mut reports, &"a".into(), Some(report("a", 2)));
        refreshed(&mut reports, &"b".into(), None);
        assert_eq!(seen(&reports), [("a", 2)]);
    }

    #[test]
    fn what_the_host_tells_by_itself_changes_only_what_is_there() {
        let hidden = Report {
            is_on: Some(false),
            ..report("a", 1)
        };
        let mut reports = vec![hidden];
        pushed(&mut reports, report("other", 2));
        pushed(&mut reports, report("a", 2));
        assert_eq!(seen(&reports), [("a", 2)]);
        assert_eq!(reports[0].is_on, Some(false));
    }

    #[test]
    fn a_failure_marks_only_what_was_asked_for() {
        let mut reports = vec![report("a", 1), report("b", 1)];
        let tried = reports.clone();
        pushed(&mut reports, report("b", 2));
        failed(&mut reports, &tried);
        assert!(reports[0].is_stale && !reports[1].is_stale);
        // The same reading does not make it good again.
        pushed(&mut reports, report("a", 1));
        assert!(reports[0].is_stale);
        pushed(&mut reports, report("a", 2));
        assert!(!reports[0].is_stale);
    }

    #[test]
    fn a_source_that_wants_to_be_left_alone_is_remembered() {
        let deferred = |minute| Report {
            deferred_until: Some(NOW + 1.hour()),
            ..report("a", minute)
        };
        let mut reports = vec![deferred(1)];
        refreshed(&mut reports, &"a".into(), Some(deferred(1)));
        assert!(reports[0].knows_deferral);
        pushed(&mut reports, deferred(2));
        assert!(reports[0].knows_deferral);
        pushed(&mut reports, report("a", 3));
        assert!(!reports[0].knows_deferral);
    }

    #[test]
    fn the_next_time_depends_on_what_came() {
        let seconds = |reports: &[Report], ago: i64| {
            let at = NOW - ago.seconds();
            next_poll(reports, Some(at), NOW).as_secs()
        };
        assert_eq!(seconds(&[report("a", 0)], 0), 300);
        assert_eq!(seconds(&[report("a", 0)], 120), 180);
        assert_eq!(seconds(&[report("a", 0)], 1000), 1);
        assert_eq!(seconds(&[report("a", 0), error("b", None)], 0), 60);
        let limited = error("b", Some(NOW + 90.seconds()));
        assert_eq!(seconds(std::slice::from_ref(&limited), 0), 90);
        let manual = Report {
            is_manual: true,
            ..error("b", None)
        };
        assert_eq!(seconds(&[manual], 0), 300);
        assert_eq!(next_poll(&[], None, NOW).as_secs(), 300);
    }
}
