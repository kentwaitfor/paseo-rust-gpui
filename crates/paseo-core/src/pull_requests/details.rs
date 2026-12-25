//! What a check has to say about itself.

use super::Pipeline;

const MOST_LINES: usize = 200;
const LARGEST: usize = 16 * 1024;
/// How many failed jobs of a check are shown.
const MOST_JOBS: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct CheckDetails {
    pub run: u64,
    pub workflow_run: Option<u64>,
    pub name: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub url: Option<String>,
    pub details_url: Option<String>,
    pub output: Option<Output>,
    pub annotations: Vec<Annotation>,
    pub failed_jobs: Vec<(Job, Option<LogEnd>)>,
    /// The host has more than this.
    pub is_cut: bool,
    /// Only GitLab has it.
    pub pipeline: Option<Pipeline>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub title: Option<String>,
    pub summary: Option<String>,
    pub text: Option<String>,
}

/// A remark of a check about some lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    pub path: Option<String>,
    pub first_line: Option<u64>,
    pub last_line: Option<u64>,
    pub level: Option<String>,
    pub message: Option<String>,
    pub title: Option<String>,
    pub more: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub url: Option<String>,
    pub completed_at: Option<String>,
}

impl Job {
    /// The jobs that failed, and whether some of them are left out.
    pub fn failed(jobs: Vec<Self>) -> (Vec<Self>, bool) {
        let failed = |job: &Self| {
            let words = ["failure", "cancelled", "timed_out", "action_required"];
            let conclusion = job.conclusion.as_deref();
            conclusion.is_some_and(|conclusion| words.contains(&conclusion))
        };
        let mut jobs: Vec<Self> = jobs.into_iter().filter(failed).collect();
        let is_cut = jobs.len() > MOST_JOBS;
        jobs.truncate(MOST_JOBS);
        (jobs, is_cut)
    }
}

/// The last lines of a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEnd {
    pub text: String,
    pub is_cut: bool,
}

impl LogEnd {
    pub fn of(log: &str) -> Self {
        let mut breaks = log.rmatch_indices('\n');
        let end = match breaks.nth(MOST_LINES - 1) {
            Some((place, _)) => &log[place + 1..],
            None => log,
        };
        let mut from = end.len().saturating_sub(LARGEST);
        while !end.is_char_boundary(from) {
            from += 1;
        }
        let text = end[from..].to_owned();
        Self {
            is_cut: text.len() < log.len(),
            text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_a_log_has_few_lines_and_is_small() {
        let lines = |count: usize| {
            let lines: Vec<String> = (0..count).map(|line| line.to_string()).collect();
            lines.join("\n")
        };
        let whole = LogEnd::of(&lines(200));
        assert_eq!((whole.text, whole.is_cut), (lines(200), false));
        let end = LogEnd::of(&lines(201));
        assert!(end.text.starts_with("1\n2\n") && end.is_cut);
        // `é` has two bytes, and only whole letters count.
        let wide = LogEnd::of(&format!("{}a", "é".repeat(LARGEST)));
        assert_eq!((wide.text.len(), wide.is_cut), (LARGEST - 1, true));
    }

    #[test]
    fn only_some_failed_jobs_are_shown() {
        let job = |id: u64, conclusion: Option<&str>| Job {
            id,
            name: String::new(),
            status: None,
            conclusion: conclusion.map(str::to_owned),
            url: None,
            completed_at: None,
        };
        let some = vec![
            job(1, Some("success")),
            job(2, Some("timed_out")),
            job(3, None),
        ];
        assert_eq!(Job::failed(some), (vec![job(2, Some("timed_out"))], false));
        let many = (0..6).map(|id| job(id, Some("failure"))).collect();
        let (left, is_cut) = Job::failed(many);
        assert_eq!((left.len(), is_cut), (MOST_JOBS, true));
    }
}
