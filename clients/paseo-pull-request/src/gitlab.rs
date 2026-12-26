//! What only GitLab has.

use paseo_protocol::CheckoutCheckDetailsPipelineStagesItemJobsItem as Job;
use serde::Deserialize;
use serde_json::Value;

use crate::check::{CheckStatus, Kind};

/// What the daemon passes on from GitLab.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Facts {
    approvals_required: f64,
    approvals_given: f64,
    pipeline_status: Option<String>,
    pipeline_id: Option<f64>,
    pipeline_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Approvals {
    pub given: u64,
    pub required: u64,
}

impl Approvals {
    pub const fn are_enough(self) -> bool {
        self.given >= self.required
    }

    pub fn label(self) -> String {
        format!("{} of {} approvals", self.given, self.required)
    }
}

/// The last run of all jobs. They are asked for by themselves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pipeline {
    pub id: u64,
    /// In GitLab's words. Empty if it does not tell.
    pub status: String,
    pub url: Option<String>,
}

impl Pipeline {
    pub fn kind(&self) -> Kind {
        kind(&self.status, false)
    }

    /// More will happen in it.
    pub fn is_active(&self) -> bool {
        matches!(
            self.status.as_str(),
            "created"
                | "waiting_for_resource"
                | "preparing"
                | "pending"
                | "running"
                | "canceling"
                | "scheduled"
        )
    }
}

impl Facts {
    /// `None` for another host, and for what does not have the shape.
    pub fn read(told: Option<&Value>) -> Option<Self> {
        let told = told.filter(|told| told["forge"] == "gitlab")?;
        Self::deserialize(told).ok()
    }

    pub fn approvals(&self) -> Option<Approvals> {
        let required = self.approvals_required as u64;
        let given = self.approvals_given as u64;
        (required > 0).then_some(Approvals { given, required })
    }

    pub fn pipeline(self) -> Option<Pipeline> {
        Some(Pipeline {
            id: self.pipeline_id? as u64,
            status: self.pipeline_status.unwrap_or_default(),
            url: self.pipeline_url.filter(|url| !url.is_empty()),
        })
    }
}

fn kind(status: &str, may_fail: bool) -> Kind {
    let is_manual = status == "manual";
    let status = match status {
        "success" | "passed" => CheckStatus::Success,
        "failed" => CheckStatus::Failure,
        "canceled" | "cancelled" | "skipped" => CheckStatus::Skipped,
        _ => CheckStatus::Pending,
    };
    let traits: &[&str] = match (is_manual, status, may_fail) {
        (true, _, true) => &["manual"],
        (true, _, false) => &["manual", "action_required"],
        (false, CheckStatus::Failure, true) => &["warning"],
        _ => &[],
    };
    Kind::new(status, traits.iter().copied())
}

/// How a job is shown.
pub fn job(job: &Job) -> Kind {
    kind(&job.status, job.allow_failure == Some(true))
}

/// How a stage is shown, by GitLab's word for it.
pub fn stage(status: &str) -> Kind {
    kind(status, false)
}

/// How long a job took. `None` if nobody knows, or if it didn't start.
pub fn duration(job: &Job) -> Option<String> {
    let seconds = job.duration_seconds.flatten()?.0;
    if seconds <= 0. {
        return None;
    }
    let seconds = seconds as u64;
    let (minutes, hours) = (seconds / 60, seconds / 3600);
    Some(match (hours, minutes % 60, seconds % 60) {
        (0, 0, seconds) => format!("{seconds}s"),
        (0, minutes, 0) => format!("{minutes}m"),
        (0, minutes, seconds) => format!("{minutes}m {seconds}s"),
        (hours, 0, _) => format!("{hours}h"),
        (hours, minutes, _) => format!("{hours}h {minutes}m"),
    })
}
