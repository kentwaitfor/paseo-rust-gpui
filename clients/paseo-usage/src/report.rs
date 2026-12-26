//! What a daemon tells about one account.

use std::fmt;

use jiff::Timestamp;
use paseo_protocol::{
    Number, ProviderUsage, ProviderUsageBalance, ProviderUsageBalanceUnit, ProviderUsageDetail,
    ProviderUsageStatus, ProviderUsageTone, ProviderUsageWindow, StatusMessagePayload,
    UsageProblem, UsageRefresh, UsageReportEntry, UsageReportEntryLoginErrorsItemReport,
    UsageReportEntryReport, UsageReportEntryReportAvailable, UsageReportEntryReportError,
};
use serde::Deserialize;

macro_rules! ids {
    ($($(#[$about:meta])* $name:ident,)+) => {
        $(
            $(#[$about])*
            #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
            pub struct $name(pub String);

            impl fmt::Display for $name {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str(&self.0)
                }
            }

            impl From<&str> for $name {
                fn from(id: &str) -> Self {
                    Self(id.into())
                }
            }
        )+
    };
}

ids! {
    /// Names an account at a source.
    ReportId,
    /// Names who tells of usage, such as a provider.
    SourceId,
}

/// How bad it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Default,
    Ok,
    Warning,
    Danger,
}

/// A share of something that comes back after a time.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Window {
    pub id: String,
    pub label: String,
    /// It can be empty.
    pub short_label: Option<String>,
    /// Whether the source wants it in a summary.
    pub is_summary: bool,
    pub used: Option<f64>,
    pub remaining: Option<f64>,
    pub resets_at: Option<Timestamp>,
    pub seconds: Option<f64>,
    pub runs_out_at: Option<Timestamp>,
    pub tone: Option<Tone>,
}

impl Window {
    /// In percent.
    pub fn used(&self) -> Option<f64> {
        self.used.or_else(|| Some(100. - self.remaining?))
    }

    /// In percent.
    pub fn remaining(&self) -> Option<f64> {
        self.remaining.or_else(|| Some(100. - self.used()?))
    }

    /// As the source says, or by how much is used.
    pub fn tone(&self) -> Tone {
        self.tone.unwrap_or_else(|| match self.used() {
            Some(used) if used > 90. => Tone::Danger,
            Some(used) if used >= 70. => Tone::Warning,
            _ => Tone::Default,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Dollars,
    Tokens,
    /// Credits or requests.
    Pieces,
}

/// Something that is spent.
#[derive(Debug, Clone, PartialEq)]
pub struct Balance {
    pub id: String,
    pub label: String,
    /// It can be empty.
    pub short_label: Option<String>,
    pub used: Option<f64>,
    pub remaining: Option<f64>,
    pub limit: Option<f64>,
    pub unit: Unit,
    pub resets_at: Option<Timestamp>,
    pub tone: Tone,
}

/// What a balance says of itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    OfLimit { used: Option<f64>, limit: f64 },
    Remaining(f64),
    Used(f64),
}

impl Balance {
    pub fn amount(&self) -> Option<Amount> {
        if let Some(limit) = self.limit.filter(|limit| *limit > 0.) {
            let left = || Some(limit - self.remaining?);
            let used = self.used.or_else(left);
            return Some(Amount::OfLimit { used, limit });
        }
        let remaining = self.remaining.map(Amount::Remaining);
        remaining.or(self.used.map(Amount::Used))
    }
}

/// Anything else that a source tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Values {
    pub plan: Option<String>,
    /// When the source looked, if it did so before the daemon asked.
    pub observed_at: Option<Timestamp>,
    pub windows: Vec<Window>,
    pub balances: Vec<Balance>,
    pub details: Vec<Detail>,
}

/// Why an account has nothing to tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    Expired {
        at: Option<Timestamp>,
        /// The command that signs in again.
        refreshed_by: Option<String>,
    },
    Rejected {
        status: i64,
        refreshed_by: Option<String>,
    },
    NoQuota(String),
}

/// Why the last attempt failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    Unavailable(Problem),
    Error {
        error: String,
        retry_at: Option<Timestamp>,
    },
}

/// What came of the last attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Available(Values),
    Failed(Trouble),
    /// Nobody asked yet. It is asked for only if the user wants it.
    NotFetched,
}

/// Why one of several logins failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginError {
    /// Which program has the login.
    pub harness: String,
    pub trouble: Trouble,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub id: ReportId,
    pub source: SourceId,
    pub source_label: String,
    pub account: Option<String>,
    /// The text of an SVG.
    pub icon: Option<String>,
    pub fetched_at: Option<Timestamp>,
    /// Whether its card is to see before the user says anything.
    pub is_on: Option<bool>,
    /// It is asked for only if the user wants it.
    pub is_manual: bool,
    pub outcome: Outcome,
    pub successful_at: Option<Timestamp>,
    /// What the last attempt that worked told, and when.
    pub last_successful: Option<(Option<Timestamp>, Values)>,
    /// The source wants to be left alone until then.
    pub deferred_until: Option<Timestamp>,
    pub login_errors: Option<Vec<LoginError>>,
    /// Asking again failed since.
    pub is_stale: bool,
    /// The user asked again while the source wanted to be left alone.
    pub knows_deferral: bool,
}

/// The latest values, and how fresh they are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapshot<'a> {
    pub values: &'a Values,
    pub at: Option<Timestamp>,
    /// They are from before an attempt that failed.
    pub is_retained: bool,
}

impl Report {
    pub fn snapshot(&self) -> Option<Snapshot<'_>> {
        if let Outcome::Available(values) = &self.outcome {
            return Some(Snapshot {
                values,
                at: self.successful_at.or(self.fetched_at),
                is_retained: false,
            });
        }
        let (at, values) = self.last_successful.as_ref()?;
        Some(Snapshot {
            values,
            at: *at,
            is_retained: true,
        })
    }

    /// The source, with the account if there is one, such as `Claude (work)`.
    pub fn name(&self) -> String {
        match self
            .account
            .as_deref()
            .filter(|account| !account.is_empty())
        {
            Some(account) => format!("{} ({account})", self.source_label),
            None => self.source_label.clone(),
        }
    }

    /// Until when the source wants to be left alone, if it told values.
    pub const fn deferral(&self) -> Option<Timestamp> {
        match self.outcome {
            Outcome::Available(_) => self.deferred_until,
            _ => None,
        }
    }

    /// Remembers that the user asked for this one.
    #[must_use]
    pub const fn acknowledged(mut self) -> Self {
        if self.deferral().is_some() {
            self.knows_deferral = true;
        }
        self
    }
}

fn time(text: &str) -> Option<Timestamp> {
    text.parse().ok()
}

fn time_of(text: Option<Option<String>>) -> Option<Timestamp> {
    time(&text.flatten()?)
}

fn number(value: Option<Option<Number>>) -> Option<f64> {
    Some(value.flatten()?.0)
}

impl From<ProviderUsageTone> for Tone {
    fn from(tone: ProviderUsageTone) -> Self {
        match tone {
            ProviderUsageTone::Default => Self::Default,
            ProviderUsageTone::Ok => Self::Ok,
            ProviderUsageTone::Warning => Self::Warning,
            ProviderUsageTone::Danger => Self::Danger,
        }
    }
}

impl From<ProviderUsageWindow> for Window {
    fn from(told: ProviderUsageWindow) -> Self {
        Self {
            id: told.id,
            label: told.label,
            short_label: told.short_label,
            is_summary: told.summary == Some(true),
            used: number(told.used_pct),
            remaining: number(told.remaining_pct),
            resets_at: time_of(told.resets_at),
            seconds: told.duration_seconds.map(|seconds| seconds.0),
            runs_out_at: time_of(told.runs_out_at),
            tone: told.tone.map(Into::into),
        }
    }
}

impl From<ProviderUsageBalance> for Balance {
    fn from(told: ProviderUsageBalance) -> Self {
        Self {
            id: told.id,
            label: told.label,
            short_label: told.short_label,
            used: number(told.used),
            remaining: number(told.remaining),
            limit: number(told.limit),
            unit: match told.unit {
                ProviderUsageBalanceUnit::Usd => Unit::Dollars,
                ProviderUsageBalanceUnit::Tokens => Unit::Tokens,
                ProviderUsageBalanceUnit::Credits | ProviderUsageBalanceUnit::Requests => {
                    Unit::Pieces
                }
            },
            resets_at: time_of(told.resets_at),
            tone: told.tone.map(Into::into).unwrap_or_default(),
        }
    }
}

impl From<ProviderUsageDetail> for Detail {
    fn from(told: ProviderUsageDetail) -> Self {
        Self {
            label: told.label,
            value: told.value,
        }
    }
}

fn all<T: From<U>, U>(told: impl IntoIterator<Item = U>) -> Vec<T> {
    told.into_iter().map(Into::into).collect()
}

impl From<UsageReportEntryReportAvailable> for Values {
    fn from(told: UsageReportEntryReportAvailable) -> Self {
        Self {
            plan: told.plan_label,
            observed_at: told.observed_at.as_deref().and_then(time),
            windows: all(told.windows),
            balances: all(told.balances.unwrap_or_default()),
            details: all(told.details.unwrap_or_default()),
        }
    }
}

impl From<UsageProblem> for Problem {
    fn from(told: UsageProblem) -> Self {
        match told {
            UsageProblem::Expired(told) => Self::Expired {
                at: time(&told.expires_at),
                refreshed_by: told.refreshed_by,
            },
            UsageProblem::Rejected(told) => Self::Rejected {
                status: told.status,
                refreshed_by: told.refreshed_by,
            },
            UsageProblem::NoQuota(told) => Self::NoQuota(told.detail),
        }
    }
}

impl From<UsageReportEntryReportError> for Trouble {
    fn from(told: UsageReportEntryReportError) -> Self {
        Self::Error {
            error: told.error,
            retry_at: told.retry_at.as_deref().and_then(time),
        }
    }
}

impl From<UsageReportEntry> for Report {
    fn from(told: UsageReportEntry) -> Self {
        let outcome = match told.report {
            UsageReportEntryReport::Available(told) => Outcome::Available((*told).into()),
            UsageReportEntryReport::Unavailable(told) => {
                Outcome::Failed(Trouble::Unavailable(told.problem.into()))
            }
            UsageReportEntryReport::Error(told) => Outcome::Failed((*told).into()),
            UsageReportEntryReport::NotFetched(_) => Outcome::NotFetched,
        };
        let login_errors = told.login_errors.map(|errors| {
            let errors = errors.into_iter().map(|own| LoginError {
                harness: own.harness,
                trouble: match own.report {
                    UsageReportEntryLoginErrorsItemReport::Unavailable(told) => {
                        Trouble::Unavailable(told.problem.into())
                    }
                    UsageReportEntryLoginErrorsItemReport::Error(told) => (*told).into(),
                },
            });
            errors.collect()
        });
        let last = told.last_successful;
        Self {
            id: ReportId(told.id),
            source: SourceId(told.source_id),
            source_label: told.source_label,
            account: told.account.label,
            icon: told.icon,
            fetched_at: time(&told.fetched_at),
            is_on: told.default_enabled,
            is_manual: told.refresh == Some(UsageRefresh::Manual),
            outcome,
            successful_at: told.successful_at.as_deref().and_then(time),
            last_successful: last.map(|last| (time(&last.fetched_at), last.report.into())),
            deferred_until: told.refresh_deferred.and_then(|own| time(&own.retry_at)),
            login_errors,
            is_stale: false,
            knows_deferral: false,
        }
    }
}

/// Those that a daemon before 0.11 can tell of. It sends no icons.
fn icon_before(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "claude" => include_str!("../icons/claude.svg"),
        "codex" => include_str!("../icons/codex.svg"),
        "copilot" => include_str!("../icons/copilot.svg"),
        "cursor" => include_str!("../icons/cursor.svg"),
        "grok" => include_str!("../icons/grok.svg"),
        "kimi" => include_str!("../icons/kimi.svg"),
        "minimax" => include_str!("../icons/minimax.svg"),
        "zai" => include_str!("../icons/zai.svg"),
        _ => return None,
    })
}

impl Report {
    /// The one that a daemon tells by itself. `None` if this is about something else.
    pub fn changed(told: &StatusMessagePayload) -> Option<Self> {
        if told.status != "usage_report_changed" {
            return None;
        }
        let entry = UsageReportEntry::deserialize(told.extra.get("report")?).ok()?;
        Some(entry.into())
    }

    /// From a daemon before 0.11, which knows providers only. `at` is when it told all of them.
    pub fn of_provider(told: ProviderUsage, at: &str) -> Self {
        let error = told.error.flatten().unwrap_or_default();
        let outcome = match told.status {
            ProviderUsageStatus::Available => Outcome::Available(Values {
                plan: told.plan_label,
                observed_at: None,
                windows: all(told.windows),
                balances: all(told.balances.unwrap_or_default()),
                details: all(told.details.unwrap_or_default()),
            }),
            ProviderUsageStatus::Error => Outcome::Failed(Trouble::Error {
                error,
                retry_at: None,
            }),
            ProviderUsageStatus::Unavailable => {
                Outcome::Failed(Trouble::Unavailable(Problem::NoQuota(error)))
            }
        };
        let fetched_at = told.fetched_at.flatten();
        Self {
            icon: icon_before(&told.provider_id).map(Into::into),
            id: ReportId(told.provider_id.clone()),
            source: SourceId(told.provider_id),
            source_label: told.display_name,
            account: None,
            fetched_at: time(fetched_at.as_deref().unwrap_or(at)),
            is_on: None,
            is_manual: false,
            outcome,
            successful_at: None,
            last_successful: None,
            deferred_until: None,
            login_errors: None,
            is_stale: false,
            knows_deferral: false,
        }
    }
}
