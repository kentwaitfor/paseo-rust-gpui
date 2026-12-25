/// How a check went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckResult {
    Success,
    Failure,
    Pending,
    Cancelled,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub result: CheckResult,
    pub url: Option<String>,
    pub workflow: Option<String>,
    /// How long it took, or has taken so far.
    pub duration: Option<String>,
    pub run: Option<u64>,
    pub workflow_run: Option<u64>,
    pub traits: Vec<Trait>,
}

/// What a client should know about a check beyond how it went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trait {
    /// Somebody has to start it.
    Manual,
    /// Nothing goes on until somebody does something.
    ActionRequired,
    /// It failed, but it may.
    Warning,
}

/// One run of a check. The highest number is the newest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub check: Check,
    pub recency: i64,
}

/// How all checks together went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    None,
    Success,
    Failure,
    Pending,
}

impl Checks {
    pub fn of(checks: &[Check]) -> Self {
        let any = |result| checks.iter().any(|check| check.result == result);
        if checks.is_empty() {
            Self::None
        } else if any(CheckResult::Failure) {
            Self::Failure
        } else if any(CheckResult::Pending) {
            Self::Pending
        } else {
            Self::Success
        }
    }
}

/// The last run of each check, in the order in which the checks first came.
pub fn newest(runs: Vec<Run>) -> Vec<Check> {
    let mut kept: Vec<Run> = Vec::with_capacity(runs.len());
    for run in runs {
        match kept.iter_mut().find(|one| one.check.name == run.check.name) {
            Some(one) if run.recency > one.recency => *one = run,
            Some(_) => {}
            None => kept.push(run),
        }
    }
    kept.into_iter().map(|run| run.check).collect()
}

/// The time between two moments in milliseconds, such as `1h 2m 5s`. `None` if the first is not known, or comes last.
pub fn lasted(from: i64, to: i64) -> Option<String> {
    if from <= 0 || to < from {
        return None;
    }
    let seconds = (to - from) / 1000;
    let parts = [
        (seconds / 3600, 'h'),
        (seconds % 3600 / 60, 'm'),
        (seconds % 60, 's'),
    ];
    let parts = parts.iter().filter(|(count, _)| *count > 0);
    let parts: Vec<String> = parts
        .map(|(count, unit)| format!("{count}{unit}"))
        .collect();
    Some(match parts.is_empty() {
        true => "0s".into(),
        false => parts.join(" "),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, result: CheckResult) -> Check {
        Check {
            name: name.into(),
            result,
            url: None,
            workflow: None,
            duration: None,
            run: None,
            workflow_run: None,
            traits: vec![],
        }
    }

    #[test]
    fn a_failure_counts_more_than_what_still_runs() {
        use CheckResult::{Cancelled, Failure, Pending, Skipped, Success};
        let all = |results: &[CheckResult]| {
            let checks: Vec<_> = results.iter().map(|&result| check("a", result)).collect();
            Checks::of(&checks)
        };
        assert_eq!(all(&[]), Checks::None);
        assert_eq!(all(&[Success, Pending, Failure]), Checks::Failure);
        assert_eq!(all(&[Success, Pending]), Checks::Pending);
        assert_eq!(all(&[Cancelled, Skipped]), Checks::Success);
    }

    #[test]
    fn only_the_last_run_of_a_check_counts() {
        let run = |name, result, recency| Run {
            check: check(name, result),
            recency,
        };
        let runs = vec![
            run("a", CheckResult::Failure, 1),
            run("b", CheckResult::Success, 5),
            run("a", CheckResult::Success, 2),
            run("b", CheckResult::Failure, 5),
        ];
        let expected = ["a", "b"].map(|name| check(name, CheckResult::Success));
        assert_eq!(newest(runs), expected);
    }

    #[test]
    fn a_time_has_only_the_parts_that_it_needs() {
        let after = |seconds: i64| lasted(1, 1 + seconds * 1000);
        for (seconds, expected) in [(0, "0s"), (59, "59s"), (3600, "1h"), (3725, "1h 2m 5s")] {
            assert_eq!(after(seconds).as_deref(), Some(expected));
        }
        assert_eq!((after(-1), lasted(0, 5)), (None, None));
    }
}
