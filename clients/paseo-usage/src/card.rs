//! What stands on the card of an account.

use jiff::{Timestamp, Zoned};

use crate::pace::{Pace, pace};
use crate::preferences::{DisplayAs, Pin};
use crate::report::{Balance, Detail, Outcome, Report, Snapshot, Tone, Trouble, Window};
use crate::{summary, text};

/// What came of the last attempt, unless it worked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Error,
    Unavailable,
}

impl Status {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "Error",
            Self::Unavailable => "Unavailable",
        }
    }
}

/// A window or a balance.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub pin: Pin,
    /// Whether the sidebar would show anything of it.
    pub can_pin: bool,
    pub label: String,
    pub value: String,
    /// When it resets, and whether it lasts until then.
    pub points: Vec<String>,
    /// In percent.
    pub meter: Option<(f64, Tone)>,
}

impl Row {
    /// What a program that reads the screen says of a row that can be pinned.
    pub fn pin_label(&self, report: &Report) -> String {
        let Self { label, value, .. } = self;
        let mut told = format!("Pin {} {label}, {value}", report.source_label);
        if !self.points.is_empty() {
            told = format!("{told} · {}", self.points.join(" · "));
        }
        told
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub plan: Option<String>,
    pub status: Option<Status>,
    /// Something to know that is no failure.
    pub notice: Option<String>,
    /// Why the last attempt failed. One line for each login.
    pub messages: Vec<String>,
    pub rows: Vec<Row>,
    pub details: Vec<Detail>,
    pub account: Option<String>,
    /// When the values are from. A report that nobody asked for has nothing to say.
    pub freshness: String,
    pub is_fetched: bool,
}

fn points(resets_at: Option<Timestamp>, is_retained: bool, now: &Zoned) -> Vec<String> {
    let Some(at) = resets_at else {
        return vec![];
    };
    let mut points = vec![text::resets_in(at, is_retained, now.timestamp())];
    points.extend(text::clock(at, now));
    points
}

/// What the pace says, and how bad that is.
fn forecast(pace: Pace, now: &Zoned) -> Option<(Option<String>, Tone)> {
    Some(match pace {
        Pace::Unknown => return None,
        Pace::Reached => (Some("Limit reached".into()), Tone::Danger),
        Pace::RunsOut(at) if at <= now.timestamp() => {
            (Some("May have run out".into()), Tone::Danger)
        }
        Pace::RunsOut(at) => {
            let time = text::clock(at, now)?;
            (Some(format!("runs out {time}")), Tone::Danger)
        }
        Pace::Tight => (None, Tone::Warning),
        Pace::OnTrack => (None, Tone::Default),
    })
}

struct Reader<'a> {
    report: &'a Report,
    snapshot: Snapshot<'a>,
    display: DisplayAs,
    now: &'a Zoned,
}

impl Reader<'_> {
    /// When the values were true, if they still tell how it goes on.
    fn observed_at(&self) -> Option<Timestamp> {
        let is_current = !self.snapshot.is_retained && !self.report.is_stale;
        let at = self.snapshot.values.observed_at.or(self.snapshot.at);
        at.filter(|_| is_current)
    }

    fn window(&self, window: &Window) -> Row {
        let share = self.display.of(window);
        let pace = pace(window, self.observed_at(), self.now.timestamp());
        let forecast = forecast(pace, self.now);
        let mut points = points(window.resets_at, self.snapshot.is_retained, self.now);
        let tone = forecast
            .as_ref()
            .map_or_else(|| window.tone(), |(_, tone)| *tone);
        points.extend(forecast.and_then(|(label, _)| label));
        let value = share.map(|share| text::share(share, self.display));
        Row {
            pin: Pin::window(self.report, window),
            can_pin: true,
            label: window.label.clone(),
            value: value.unwrap_or_else(|| text::UNKNOWN.into()),
            points,
            meter: Some((share.unwrap_or(0.), tone)),
        }
    }

    fn balance(&self, balance: &Balance) -> Row {
        let (value, share) = text::balance(balance);
        Row {
            pin: Pin::balance(self.report, balance),
            can_pin: summary::can_pin(balance),
            label: balance.label.clone(),
            value,
            points: points(balance.resets_at, self.snapshot.is_retained, self.now),
            meter: share.map(|share| (share, balance.tone)),
        }
    }

    fn rows(&self) -> Vec<Row> {
        let values = self.snapshot.values;
        let windows = values.windows.iter().map(|own| self.window(own));
        let balances = values.balances.iter().map(|own| self.balance(own));
        windows.chain(balances).collect()
    }
}

fn notice(report: &Report, now: Timestamp) -> Option<String> {
    if report.outcome == Outcome::NotFetched {
        let source = &report.source_label;
        return Some(format!(
            "Not checked yet. {source} usage updates only when you refresh it."
        ));
    }
    let until = report.deferral().filter(|_| report.knows_deferral)?;
    text::deferred(until, now)
}

fn messages(report: &Report, now: Timestamp) -> Vec<String> {
    let Outcome::Failed(trouble) = &report.outcome else {
        return vec![];
    };
    match &report.login_errors {
        Some(errors) => errors
            .iter()
            .map(|own| format!("{}: {}", own.harness, text::trouble(&own.trouble, now)))
            .collect(),
        None => vec![text::trouble(trouble, now)],
    }
}

impl Card {
    pub fn of(report: &Report, display: DisplayAs, now: &Zoned) -> Self {
        let snapshot = report.snapshot();
        let time = now.timestamp();
        let reader = snapshot.map(|snapshot| Reader {
            report,
            snapshot,
            display,
            now,
        });
        let at = snapshot.and_then(|own| own.at);
        let is_retained = snapshot.is_some_and(|own| own.is_retained);
        let values = snapshot.map(|own| own.values);
        Self {
            plan: values
                .and_then(|own| own.plan.clone())
                .filter(|plan| !plan.is_empty()),
            status: match report.outcome {
                Outcome::Failed(Trouble::Error { .. }) => Some(Status::Error),
                Outcome::Failed(Trouble::Unavailable(_)) => Some(Status::Unavailable),
                Outcome::Available(_) | Outcome::NotFetched => None,
            },
            notice: notice(report, time),
            messages: messages(report, time),
            rows: reader.map(|reader| reader.rows()).unwrap_or_default(),
            details: values.map(|own| own.details.clone()).unwrap_or_default(),
            account: report.account.clone().filter(|account| !account.is_empty()),
            freshness: text::freshness(at, is_retained, report.deferral(), time),
            is_fetched: report.outcome != Outcome::NotFetched,
        }
    }
}
