//! What a person sees of the reports, and how. It belongs to the device.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use paseo_collation::by_language;
use serde_json::{Map, Value, json};

use crate::report::{Balance, Report, ReportId, SourceId, Window};

/// Whether percentages are what is used or what is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DisplayAs {
    #[default]
    Used,
    Remaining,
}

impl DisplayAs {
    /// In percent.
    pub fn of(self, window: &Window) -> Option<f64> {
        match self {
            Self::Used => window.used(),
            Self::Remaining => window.remaining(),
        }
    }
}

/// A window and a balance can have the same ID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pinned {
    Window(String),
    Balance(String),
}

/// What the sidebar shows. It counts for every account of the source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Pin {
    pub source: SourceId,
    pub what: Pinned,
}

impl Pin {
    pub fn window(report: &Report, window: &Window) -> Self {
        Self {
            source: report.source.clone(),
            what: Pinned::Window(window.id.clone()),
        }
    }

    pub fn balance(report: &Report, balance: &Balance) -> Self {
        Self {
            source: report.source.clone(),
            what: Pinned::Balance(balance.id.clone()),
        }
    }

    fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key)?.as_str().map(str::to_owned);
        let what = text("windowId")
            .map(Pinned::Window)
            .or_else(|| text("balanceId").map(Pinned::Balance))?;
        Some(Self {
            source: SourceId(text("sourceId")?),
            what,
        })
    }

    fn to_value(&self) -> Value {
        let (key, id) = match &self.what {
            Pinned::Window(id) => ("windowId", id),
            Pinned::Balance(id) => ("balanceId", id),
        };
        json!({ "sourceId": self.source.0, key: id })
    }
}

/// A card that the user moved, and how those to see stand since.
#[derive(Debug, Clone, Copy)]
pub struct Drop<'a> {
    pub moved: &'a ReportId,
    pub after: &'a [ReportId],
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preferences {
    pub display: DisplayAs,
    /// In the order in which the user chose them. Without it, the sources say what matters.
    pub pins: Option<Vec<Pin>>,
    /// The host that the user chose.
    pub host: Option<String>,
    /// The cards that the user arranged. All hosts share it.
    pub order: Vec<ReportId>,
    /// The cards that the user turned on or off.
    pub cards: BTreeMap<ReportId, bool>,
}

fn all<T>(value: &Value, read: impl Fn(&Value) -> Option<T>) -> Option<Vec<T>> {
    value.as_array()?.iter().map(read).collect()
}

fn report_ids(value: Option<&Value>) -> Option<Vec<ReportId>> {
    all(value?, |id| Some(ReportId(id.as_str()?.into())))
}

fn cards(value: Option<&Value>) -> Option<BTreeMap<ReportId, bool>> {
    let cards = value?.as_object()?.iter();
    let read = |(id, is_on): (&String, &Value)| Some((ReportId(id.clone()), is_on.as_bool()?));
    cards.map(read).collect()
}

impl Preferences {
    /// Reads what was kept, also by earlier versions. A part that makes no sense counts as absent.
    pub fn read(kept: &Value) -> Self {
        let pins = match kept.get("pins") {
            Some(pins) => all(pins, Pin::read),
            // An empty list in the old place meant that the user chose nothing.
            None => kept
                .get("pinned")
                .and_then(|pins| all(pins, Pin::read))
                .filter(|pins| !pins.is_empty()),
        };
        let hidden = || report_ids(kept.get("cardsOff"));
        Self {
            display: match kept.get("displayAs").and_then(Value::as_str) {
                Some("remaining") => DisplayAs::Remaining,
                _ => DisplayAs::Used,
            },
            pins,
            host: kept.get("serverId").and_then(Value::as_str).map(Into::into),
            order: report_ids(kept.get("cardOrder")).unwrap_or_default(),
            cards: cards(kept.get("cardVisibility")).unwrap_or_else(|| {
                let hidden = hidden().unwrap_or_default().into_iter();
                hidden.map(|id| (id, false)).collect()
            }),
        }
    }

    pub fn to_value(&self) -> Value {
        let pins = self.pins.as_ref();
        let pins = pins.map(|pins| pins.iter().map(Pin::to_value).collect::<Vec<_>>());
        let order: Vec<_> = self.order.iter().map(|id| id.0.as_str()).collect();
        let cards = self.cards.iter();
        let cards: Map<_, _> = cards
            .map(|(id, is_on)| (id.0.clone(), json!(is_on)))
            .collect();
        json!({
            "displayAs": match self.display {
                DisplayAs::Used => "used",
                DisplayAs::Remaining => "remaining",
            },
            "pins": pins,
            "serverId": self.host,
            "cardOrder": order,
            "cardVisibility": cards,
        })
    }

    /// What is pinned. Unless the user chose, that is what a source marks, or else its first window.
    pub fn pins(&self, reports: &[Report]) -> Vec<Pin> {
        if let Some(pins) = &self.pins {
            return pins.clone();
        }
        let mut pins = vec![];
        for report in reports {
            let Some(snapshot) = report.snapshot() else {
                continue;
            };
            let windows = snapshot.values.windows.iter();
            let known: Vec<_> = windows
                .filter(|own| self.display.of(own).is_some())
                .collect();
            let has_marked = known.iter().any(|own| own.is_summary);
            let first = known.first().map(|own| own.id.as_str());
            for window in &known {
                let is_meant = if has_marked {
                    window.is_summary
                } else {
                    Some(window.id.as_str()) == first
                };
                let pin = Pin::window(report, window);
                if is_meant && !pins.contains(&pin) {
                    pins.push(pin);
                }
            }
        }
        pins
    }

    /// Pins it, or takes the pin away. The first time, the others stay as they were to see.
    pub fn toggle_pin(&mut self, pin: Pin, reports: &[Report]) {
        let mut pins = self.pins(reports);
        if pins.contains(&pin) {
            pins.retain(|own| *own != pin);
        } else {
            pins.push(pin);
        }
        self.pins = Some(pins);
    }

    /// In the order of the cards. Those that the user did not arrange follow by name.
    pub fn arranged<'a>(&self, reports: &'a [Report]) -> Vec<&'a Report> {
        let rank = |report: &Report| self.order.iter().position(|id| *id == report.id);
        let by_name = |a: &Report, b: &Report| {
            let account = |own: &Report| own.account.clone().unwrap_or_default();
            by_language(&a.source_label, &b.source_label)
                .then_with(|| by_language(&account(a), &account(b)))
                .then_with(|| by_language(&a.id.0, &b.id.0))
        };
        let mut arranged: Vec<_> = reports.iter().collect();
        arranged.sort_by(|a, b| match (rank(a), rank(b)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => by_name(a, b),
        });
        arranged
    }

    /// Those with a card, in the order of the cards.
    pub fn shown<'a>(&self, reports: &'a [Report]) -> Vec<&'a Report> {
        let mut shown = self.arranged(reports);
        shown.retain(|report| self.shows(report));
        shown
    }

    /// Whether it has a card.
    pub fn shows(&self, report: &Report) -> bool {
        let chosen = self.cards.get(&report.id).copied();
        chosen.or(report.is_on).unwrap_or(true)
    }

    pub fn show(&mut self, id: ReportId, is_on: bool) {
        self.cards.insert(id, is_on);
    }

    /// Only the card that the user moved changes its place. It goes before the one that follows it
    /// now, or after the one before if it is the last.
    pub fn arrange(&mut self, Drop { moved, after }: Drop<'_>) {
        let Some(at) = after.iter().position(|id| id == moved) else {
            return;
        };
        let is_new = |id: &&ReportId| *id != moved && !self.order.contains(id);
        let new: Vec<_> = after.iter().filter(is_new).cloned().collect();
        self.order.retain(|id| id != moved);
        self.order.extend(new);
        let place = |id: &ReportId| self.order.iter().position(|own| own == id);
        let before = || at.checked_sub(1).and_then(|at| place(&after[at]));
        let at = match after.get(at + 1) {
            Some(next) => place(next),
            None => before().map(|at| at + 1),
        };
        self.order.insert(at.unwrap_or(0), moved.clone());
    }
}
