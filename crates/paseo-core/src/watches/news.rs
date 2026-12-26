//! What is new about a pull request, in Paseo's words.

use std::collections::HashSet;

use serde_json::{Map, Value};

use super::{Activity, CheckState, Snapshot, State, Status, Watched};

/// The message with news for an agent.
pub fn text(url: &str, events: &[String]) -> String {
    let title = format!("Paseo change request update for {url}");
    let lines = std::iter::once(title.as_str()).chain(events.iter().map(String::as_str));
    lines.collect::<Vec<_>>().join("\n")
}

/// When each of these was last changed, by its id.
pub fn revisions(activity: &[Activity]) -> Map<String, Value> {
    let revisions = activity
        .iter()
        .filter_map(|one| Some((one.id.clone(), one.updated_at.clone()?.into())));
    revisions.collect()
}

impl Watched {
    /// Takes over what the code host says now, and returns what is new for agents.
    pub(super) fn take_over(&mut self, next: &Snapshot) -> Vec<String> {
        let mut events = of_checks(&self.status, &next.status);
        events.extend(self.of_activity(&next.activity));
        if next.status.state != State::Open {
            events.push(format!("Change request {}.", next.status.state.name()));
        }
        self.status.clone_from(&next.status);
        events
    }

    fn of_activity(&mut self, activity: &[Activity]) -> Vec<String> {
        let mut events = vec![];
        let mut was_reconciled = false;
        let mut seen: HashSet<_> = self.seen.iter().cloned().collect();
        // It stays missing until something is new, as in Paseo.
        let mut revisions = self.revisions.clone().unwrap_or_default();
        for one in activity {
            let is_known = seen.contains(&one.id);
            let before = revisions.get(&one.id).and_then(Value::as_str);
            let is_revised = one
                .updated_at
                .as_deref()
                .is_some_and(|at| before.is_none_or(|before| at > before));
            if is_known && !is_revised {
                continue;
            }
            if is_known && before.is_none() {
                // An older Paseo saved only the ids, so nobody knows which of it was changed since. One line about all of
                // it is better than one about each old comment.
                was_reconciled = true;
            } else {
                let word = if is_known { "Updated" } else { "New" };
                let usual = || format!("{word} {}: {}", one.kind.name(), one.url);
                events.push(one.message.clone().unwrap_or_else(usual));
            }
            if seen.insert(one.id.clone()) {
                self.seen.push(one.id.clone());
            }
            if let Some(at) = &one.updated_at {
                revisions.insert(one.id.clone(), at.as_str().into());
            }
        }
        if was_reconciled {
            events.push(format!(
                "Existing review activity reconciled after watcher upgrade; recheck current status: {}",
                self.url
            ));
        }
        if !events.is_empty() {
            self.revisions = Some(revisions);
        }
        events
    }
}

fn of_checks(before: &Status, next: &Status) -> Vec<String> {
    let commit = &next.head_sha;
    let is_same_commit = *commit == before.head_sha;
    let had_failed = |id: &str| {
        let mut failed = before.checks.iter();
        failed.any(|check| check.state == CheckState::Failed && check.id == id)
    };
    let failed = next.checks.iter().filter(|check| {
        check.state == CheckState::Failed && !(is_same_commit && had_failed(&check.id))
    });
    let failed = failed.map(|check| {
        let name = Value::from(check.name.as_str());
        let url = check.url.as_ref();
        let url = url.map_or(String::new(), |url| format!(" ({url})"));
        format!("Check failed on {commit}: {name}{url}")
    });
    let mut events: Vec<_> = failed.collect();
    let has_passed = next.checks_state == CheckState::Passed;
    if has_passed && !(is_same_commit && before.checks_state == CheckState::Passed) {
        events.push(format!("Checks passed on {commit}."));
    } else if events.is_empty()
        && is_same_commit
        && next.checks_state == CheckState::Failed
        && is_running(before)
        && !is_running(next)
    {
        events.push(format!("Checks settled with failures on {commit}."));
    }
    events
}

fn is_running(status: &Status) -> bool {
    let mut checks = status.checks.iter();
    status.checks_state == CheckState::Pending
        || checks.any(|check| check.state == CheckState::Pending)
}
