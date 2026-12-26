//! What the sidebar shows of the usage.

use crate::amount::{percent, short_amount};
use crate::preferences::{Pin, Preferences};
use crate::report::{Amount, Balance, Outcome, Report, ReportId, Tone, Trouble, Window};
use crate::text;

/// A window or a balance of one account that is pinned.
#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    /// Says it in full, such as `Claude Session 31% used`.
    pub label: String,
    /// Such as `31%` or `$14/$50`.
    pub text: String,
    /// Such as `5h`. It can be empty.
    pub short_label: String,
    /// Only the period, if the short label names one.
    pub compact_label: String,
    /// The share of a window, in percent. A balance has none.
    pub meter: Option<(f64, Tone)>,
}

/// What is pinned of one account.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub id: ReportId,
    /// The text of an SVG.
    pub icon: Option<String>,
    /// The values are from before an attempt that failed.
    pub has_error: bool,
    pub values: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Loading,
    Summary {
        sources: Vec<Source>,
        /// Whether all have answered.
        is_complete: bool,
    },
    /// Nothing that is pinned has a value, so that only the name shows.
    Entry,
}

impl Item {
    /// `is_pending` while a host may still come, and `is_settled` once its list came or failed.
    pub fn of(sources: Vec<Source>, is_pending: bool, is_settled: bool) -> Self {
        if !sources.is_empty() {
            return Self::Summary {
                sources,
                is_complete: is_settled,
            };
        }
        if is_pending || !is_settled {
            Self::Loading
        } else {
            Self::Entry
        }
    }
}

/// What a program that reads the screen says of it.
pub fn label(sources: &[Source]) -> String {
    let values = sources.iter().flat_map(|source| &source.values);
    let values: Vec<_> = values.map(|value| value.label.as_str()).collect();
    let has_error = sources.iter().any(|source| source.has_error);
    let error = if has_error {
        format!(", {}", text::REFRESH_FAILED)
    } else {
        String::new()
    };
    format!("Usage: {}{error}", values.join(", "))
}

/// How much of the values there is room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Meters,
    Labels,
    /// With periods only.
    Compact,
    Values,
    /// The values alone, on up to two lines.
    Wrapped,
}

impl Layout {
    pub fn suffix(self, value: &Value) -> &str {
        match self {
            Self::Meters | Self::Labels => &value.short_label,
            Self::Compact => &value.compact_label,
            Self::Values | Self::Wrapped => "",
        }
    }
}

/// A narrower meter looks like dirt.
pub const LEAST_METER: f32 = 16.;
pub const METER_GAP: f32 = 4.;

/// How wide the values are on one line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Widths {
    pub labels: f32,
    pub compact: f32,
    pub values: f32,
}

impl Widths {
    /// The one that says most in the space there is. Either all windows have a meter or none.
    pub fn choose(self, available: f32, sources: &[Source]) -> Layout {
        let values = sources.iter().flat_map(|source| &source.values);
        let meters = values.filter(|value| value.meter.is_some());
        let meters: f32 = meters.map(|_| LEAST_METER + METER_GAP).sum();
        if meters > 0. && self.labels + meters <= available {
            Layout::Meters
        } else if self.labels <= available {
            Layout::Labels
        } else if self.compact <= available && self.compact > self.values {
            Layout::Compact
        } else if self.values <= available {
            Layout::Values
        } else {
            Layout::Wrapped
        }
    }
}

/// Such as `5h`, `wk` or `mo`.
fn period(word: &str) -> Option<String> {
    let word = word.to_lowercase();
    match word.as_str() {
        "wk" | "weekly" => return Some("wk".into()),
        "mo" | "monthly" => return Some("mo".into()),
        _ => {}
    }
    let digits = word.strip_suffix(['s', 'm', 'h', 'd'])?;
    let is_number = !digits.is_empty() && digits.bytes().all(|own| own.is_ascii_digit());
    is_number.then_some(word)
}

fn compact_label(short: &str) -> String {
    let mut words = short.split_whitespace();
    let first = words.next().and_then(period);
    first
        .or_else(|| words.next_back().and_then(period))
        .unwrap_or_default()
}

fn of_window(report: &Report, window: &Window, preferences: &Preferences) -> Option<Value> {
    let share = preferences.display.of(window)?;
    let short_label = window.short_label.as_ref().unwrap_or(&window.label);
    let told = text::share(share, preferences.display);
    Some(Value {
        label: format!("{} {} {told}", report.name(), window.label),
        text: percent(share),
        short_label: short_label.clone(),
        compact_label: compact_label(short_label),
        meter: Some((share, window.tone())),
    })
}

fn short_balance(balance: &Balance) -> Option<String> {
    let write = |value| short_amount(value, balance.unit);
    match balance.amount()? {
        Amount::OfLimit { used, limit } => Some(format!("{}/{}", write(used?), write(limit))),
        Amount::Remaining(value) | Amount::Used(value) => Some(write(value)),
    }
}

/// Whether the sidebar would show anything of it.
pub fn can_pin(balance: &Balance) -> bool {
    short_balance(balance).is_some()
}

fn of_balance(report: &Report, balance: &Balance) -> Option<Value> {
    let text = short_balance(balance)?;
    let short_label = balance.short_label.as_ref().unwrap_or(&balance.label);
    let (told, _) = text::balance(balance);
    Some(Value {
        label: format!("{} {} {told}", report.name(), balance.label),
        text,
        short_label: short_label.clone(),
        compact_label: compact_label(short_label),
        meter: None,
    })
}

/// The accounts in the order of their cards, each with its windows and then its balances.
pub fn sources(reports: &[Report], preferences: &Preferences) -> Vec<Source> {
    let pins = preferences.pins(reports);
    let source = |report: &Report| {
        let values = report.snapshot()?.values;
        let windows = values.windows.iter();
        let windows = windows.filter(|own| pins.contains(&Pin::window(report, own)));
        let windows = windows.filter_map(|own| of_window(report, own, preferences));
        let balances = values.balances.iter();
        let balances = balances.filter(|own| pins.contains(&Pin::balance(report, own)));
        let balances = balances.filter_map(|own| of_balance(report, own));
        let values: Vec<_> = windows.chain(balances).collect();
        (!values.is_empty()).then(|| Source {
            id: report.id.clone(),
            icon: report.icon.clone(),
            has_error: matches!(report.outcome, Outcome::Failed(Trouble::Error { .. })),
            values,
        })
    };
    let shown = preferences.shown(reports).into_iter();
    shown.filter_map(source).collect()
}
