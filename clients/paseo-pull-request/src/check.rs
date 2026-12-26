//! What the host tests by itself, such as a build.

use paseo_protocol::CheckoutPrStatusChecksItem as Told;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub workflow: Option<String>,
    pub status: CheckStatus,
    pub kind: Kind,
    /// How long it took, or how long it has been running.
    pub timing: Option<String>,
    pub url: String,
    pub runs: Runs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckStatus {
    Success,
    Failure,
    Pending,
    Skipped,
    Cancelled,
}

impl CheckStatus {
    /// Whatever nobody knows is still running.
    pub(crate) fn new(status: &str) -> Self {
        match status {
            "success" => Self::Success,
            "failure" => Self::Failure,
            "skipped" => Self::Skipped,
            "cancelled" => Self::Cancelled,
            _ => Self::Pending,
        }
    }

    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::Pending => "pending",
            Self::Skipped => "skipped",
            Self::Cancelled => "cancelled",
        }
    }
}

/// How a check is shown, in the order of the list: first what a person can do something about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    ActionRequired,
    Warning,
    Failure,
    Pending,
    /// Somebody can start it.
    Manual,
    Success,
    Ignored,
}

impl Kind {
    const ALL: [Self; 7] = [
        Self::ActionRequired,
        Self::Warning,
        Self::Failure,
        Self::Pending,
        Self::Manual,
        Self::Success,
        Self::Ignored,
    ];

    pub(crate) fn new<'a>(
        status: CheckStatus,
        traits: impl IntoIterator<Item = &'a str> + Clone,
    ) -> Self {
        let has = |name| traits.clone().into_iter().any(|one| one == name);
        if has("action_required") {
            Self::ActionRequired
        } else if has("warning") {
            Self::Warning
        } else if has("manual") {
            Self::Manual
        } else {
            match status {
                CheckStatus::Success => Self::Success,
                CheckStatus::Failure => Self::Failure,
                CheckStatus::Skipped | CheckStatus::Cancelled => Self::Ignored,
                CheckStatus::Pending => Self::Pending,
            }
        }
    }

    /// Paseo's name of it.
    pub const fn id(self) -> &'static str {
        match self {
            Self::ActionRequired => "actionRequired",
            Self::Warning => "warning",
            Self::Failure => "failure",
            Self::Pending => "pending",
            Self::Manual => "manual",
            Self::Success => "success",
            Self::Ignored => "ignored",
        }
    }

    const fn words(self) -> &'static str {
        match self {
            Self::ActionRequired => "needs action",
            Self::Warning => "warning",
            Self::Failure => "failing",
            Self::Pending => "in progress",
            Self::Manual => "manual",
            Self::Success => "successful",
            Self::Ignored => "skipped",
        }
    }
}

/// The numbers under which the host knows more about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Runs {
    pub check: Option<u64>,
    pub workflow: Option<u64>,
}

impl Runs {
    /// There is more to ask for.
    pub const fn is_known(self) -> bool {
        self.check.is_some() || self.workflow.is_some()
    }
}

/// Tells a check from the others, also after a refresh.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CheckKey {
    Run(u64),
    Workflow(u64),
    Named { name: String, url: String },
}

impl Check {
    /// `otherwise` is where the pull request is.
    pub(crate) fn read(told: &Told, otherwise: &str) -> Self {
        let status = CheckStatus::new(&told.status);
        let traits = told.traits.as_deref().unwrap_or_default();
        let duration = told.duration.as_deref().filter(|text| !text.is_empty());
        Self {
            name: told.name.clone(),
            workflow: told.workflow.clone().filter(|text| !text.is_empty()),
            status,
            kind: Kind::new(status, traits.iter().map(String::as_str)),
            timing: duration.map(|duration| match status {
                CheckStatus::Pending => format!("running {duration}"),
                _ => duration.into(),
            }),
            url: told.url.clone().unwrap_or_else(|| otherwise.into()),
            runs: Runs {
                check: told.check_run_id.as_ref().map(|id| id.0 as u64),
                workflow: told.workflow_run_id.as_ref().map(|id| id.0 as u64),
            },
        }
    }

    pub fn key(&self) -> CheckKey {
        match self.runs {
            Runs {
                check: Some(id), ..
            } => CheckKey::Run(id),
            Runs {
                workflow: Some(id), ..
            } => CheckKey::Workflow(id),
            _ => CheckKey::Named {
                name: self.name.clone(),
                url: self.url.clone(),
            },
        }
    }

    /// Its output can help an agent.
    pub const fn is_for_chat(&self) -> bool {
        matches!(self.status, CheckStatus::Failure)
    }
}

/// The worst that happens in the checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    ActionRequired,
    Failure,
    Pending,
    Success,
    /// There are no checks.
    None,
}

impl Outcome {
    pub const fn headline(self) -> &'static str {
        match self {
            Self::ActionRequired => "Some checks need your attention",
            Self::Failure => "Some checks were not successful",
            Self::Pending => "Some checks haven't completed yet",
            Self::Success => "All checks have passed",
            Self::None => "No checks",
        }
    }
}

/// The checks of one kind. There is at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group<'a> {
    pub kind: Kind,
    pub checks: Vec<&'a Check>,
}

impl Group<'_> {
    /// Such as "2 failing".
    pub fn count(&self) -> String {
        format!("{} {}", self.checks.len(), self.kind.words())
    }

    /// Such as "2 failing checks".
    pub fn label(&self) -> String {
        let noun = noun(self.checks.len());
        format!("{} {noun}", self.count())
    }
}

const fn noun(count: usize) -> &'static str {
    if count == 1 { "check" } else { "checks" }
}

/// All that is said about the checks together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary<'a> {
    pub outcome: Outcome,
    pub groups: Vec<Group<'a>>,
}

impl<'a> Summary<'a> {
    pub fn of(checks: &'a [Check]) -> Self {
        let groups: Vec<_> = Kind::ALL
            .into_iter()
            .map(|kind| Group {
                kind,
                checks: checks.iter().filter(|check| check.kind == kind).collect(),
            })
            .filter(|group| !group.checks.is_empty())
            .collect();
        let has = |kind| groups.iter().any(|group| group.kind == kind);
        let outcome = if checks.is_empty() {
            Outcome::None
        } else if has(Kind::ActionRequired) {
            Outcome::ActionRequired
        } else if has(Kind::Failure) || has(Kind::Warning) {
            Outcome::Failure
        // One that somebody has to start is waiting too, if its status says so.
        } else if checks.iter().any(|one| one.status == CheckStatus::Pending) {
            Outcome::Pending
        } else {
            Outcome::Success
        };
        Self { outcome, groups }
    }

    pub fn total(&self) -> usize {
        self.groups.iter().map(|group| group.checks.len()).sum()
    }

    /// What follows the counts.
    pub fn noun(&self) -> &'static str {
        noun(self.total())
    }

    /// Such as "2 failing, 4 in progress, 1 successful checks". Empty without checks.
    pub fn detail(&self) -> String {
        if self.groups.is_empty() {
            return String::new();
        }
        let counts: Vec<_> = self.groups.iter().map(Group::count).collect();
        format!("{} {}", counts.join(", "), self.noun())
    }
}

/// How many there are of each kind, in the order of the small counts. Ignored ones don't count.
pub fn count(kinds: impl IntoIterator<Item = Kind>) -> Vec<(Kind, usize)> {
    let mut counts = [
        Kind::Success,
        Kind::Failure,
        Kind::Warning,
        Kind::ActionRequired,
        Kind::Manual,
        Kind::Pending,
    ]
    .map(|kind| (kind, 0));
    for kind in kinds {
        if let Some((_, count)) = counts.iter_mut().find(|(one, _)| *one == kind) {
            *count += 1;
        }
    }
    counts.into_iter().filter(|(_, count)| *count > 0).collect()
}
