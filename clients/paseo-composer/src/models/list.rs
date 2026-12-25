//! What is in the list now, and what the keys do in it.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use paseo_text_match::{Leniency, Search, Text};

use super::provider::{Fold, Models, Offer, Parts, Provider, Row};

/// How high it is with several providers, and at most.
const HIGHEST: u16 = 392;
const LOWEST: u16 = 220;
/// Everything but the rows.
const AROUND: u16 = 96;
const ROW: u16 = 36;

/// Where the arrow keys go.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Focus {
    Rail,
    #[default]
    List,
}

/// What Return acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Active {
    Model {
        provider: String,
        model: String,
    },
    /// The fold of a provider.
    Fold(String),
}

/// What the user did in the list since it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    search: String,
    /// The provider whose models are to see.
    open: String,
    focus: Focus,
    /// Where the user went. Until then it is the chosen model.
    active: Option<Active>,
    /// The folds that the user opened or closed, by the providers.
    folds: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Model {
        row: Row,
        /// The fold that it is behind when nobody searches.
        fold: Option<Fold>,
    },
    Fold {
        provider: String,
        why: Fold,
        count: usize,
        is_open: bool,
    },
}

impl Item {
    pub fn key(&self) -> Active {
        match self {
            Self::Model { row, .. } => Active::Model {
                provider: row.provider.clone(),
                model: row.model.clone(),
            },
            Self::Fold { provider, .. } => Active::Fold(provider.clone()),
        }
    }
}

/// A provider in the rail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Railed {
    pub id: String,
    pub label: String,
    pub state: Models,
    /// Those that failed are at the end, and this is the first of them.
    pub begins_failed: bool,
}

/// What is beside the rail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pane {
    /// The models of one provider, with its name.
    Models(String, Vec<Item>),
    Loading(String),
    Failed {
        label: String,
        provider: String,
        why: String,
    },
    Found(Vec<Item>),
    /// With what was searched for.
    NothingFound(String),
}

impl Pane {
    pub fn items(&self) -> &[Item] {
        match self {
            Self::Models(_, items) | Self::Found(items) => items,
            Self::Loading(_) | Self::Failed { .. } | Self::NothingFound(_) => &[],
        }
    }
}

/// All that there is to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// Empty if there is only one provider.
    pub rail: Vec<Railed>,
    /// The place in the rail of the one whose models are to see.
    pub open: usize,
    pub focus: Focus,
    pub pane: Pane,
    /// The place in the pane. `None` while the rail has the keys.
    pub active: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    Return,
}

/// What came of a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It was for the text of the search, or for nothing.
    NotHeard,
    Moved,
    Chosen {
        provider: String,
        model: String,
    },
}

impl Offer {
    pub fn has_rail(&self) -> bool {
        self.providers.len() > 1
    }

    /// It stays the same for as long as the list is open, whatever is in it.
    pub fn height(&self) -> u16 {
        if self.has_rail() {
            return HIGHEST;
        }
        let rows = self.providers.first().map_or(0, |provider| {
            provider.rows().len() + usize::from(provider.parts().folded.is_some())
        });
        let rows = u16::try_from(rows).unwrap_or(u16::MAX);
        let height = AROUND.saturating_add(rows.saturating_mul(ROW));
        height.clamp(LOWEST, HIGHEST)
    }

    pub fn is_chosen(&self, row: &Row) -> bool {
        row.provider == self.provider && row.model == self.model
    }

    pub(super) fn find(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|provider| provider.id == id)
    }

    /// The provider whose models are to see at first.
    pub(super) fn opens_at(&self) -> Option<&Provider> {
        let is_ready = |provider: &&Provider| matches!(provider.models, Models::Ready(_));
        let chosen = self.find(&self.provider);
        let ready = || self.providers.iter().find(is_ready);
        chosen.or_else(ready).or(self.providers.first())
    }

    fn rail(&self) -> Vec<Railed> {
        match self.has_rail() {
            true => self.ordered(),
            false => Vec::new(),
        }
    }

    /// All providers, and last those that failed.
    pub(super) fn ordered(&self) -> Vec<Railed> {
        let (failed, working): (Vec<_>, Vec<_>) = self
            .providers
            .iter()
            .partition(|provider| matches!(provider.models, Models::Failed(_)));
        let first_failed = failed.first().filter(|_| !working.is_empty());
        let first_failed = first_failed.map(|provider| &provider.id);
        let all = working.iter().chain(&failed);
        let railed = all.map(|provider| Railed {
            id: provider.id.clone(),
            label: provider.label.clone(),
            state: provider.models.clone(),
            begins_failed: Some(&provider.id) == first_failed,
        });
        railed.collect()
    }
}

impl State {
    pub fn new(offer: &Offer) -> Self {
        let open = offer.opens_at();
        Self {
            search: String::new(),
            open: open.map(|provider| provider.id.clone()).unwrap_or_default(),
            focus: Focus::default(),
            active: None,
            folds: BTreeMap::new(),
        }
    }

    pub fn search(&mut self, text: &str) {
        text.clone_into(&mut self.search);
        self.active = None;
    }

    /// Goes to the models of a provider in the rail.
    pub fn open(&mut self, provider: &str) {
        provider.clone_into(&mut self.open);
        self.active = None;
        self.focus = Focus::List;
    }

    /// Opens or closes a fold.
    pub fn toggle(&mut self, provider: &str, is_open: bool) {
        self.active = Some(Active::Fold(provider.into()));
        self.focus = Focus::List;
        self.folds.insert(provider.into(), !is_open);
    }

    pub fn list(&self, offer: &Offer) -> List {
        let rail = offer.rail();
        let open = rail.iter().position(|railed| railed.id == self.open);
        let open = open.unwrap_or(0);
        let search = self.search.trim();
        let pane = if search.is_empty() {
            let shown = rail.get(open).and_then(|railed| offer.find(&railed.id));
            match shown.or(offer.providers.first()) {
                Some(provider) => models(offer, provider, &self.folds),
                None => Pane::Models(String::new(), Vec::new()),
            }
        } else {
            find(offer, search)
        };
        let has_rail_focus = !rail.is_empty() && search.is_empty() && self.focus == Focus::Rail;
        let focus = if has_rail_focus {
            Focus::Rail
        } else {
            Focus::List
        };
        let active = match focus {
            Focus::Rail => None,
            Focus::List => self.active(offer, &pane),
        };
        List {
            rail,
            open,
            focus,
            pane,
            active,
        }
    }

    fn active(&self, offer: &Offer, pane: &Pane) -> Option<usize> {
        let items = pane.items();
        let place = |key: &Active| items.iter().position(|item| item.key() == *key);
        let chosen = || match pane {
            Pane::Models(..) => place_of_chosen(offer, items),
            _ => None,
        };
        let first = (!items.is_empty()).then_some(0);
        let gone_to = self.active.as_ref().and_then(place);
        gone_to.or_else(chosen).or(first)
    }

    /// A key without Shift or anything else.
    pub fn press(&mut self, offer: &Offer, key: Move) -> Outcome {
        let list = self.list(offer);
        let items = list.pane.items();
        let has_sides = !list.rail.is_empty() && self.search.trim().is_empty();
        match (key, list.focus) {
            (Move::Up | Move::Down, Focus::Rail) => {
                let to = step(list.open, list.rail.len(), key);
                self.open.clone_from(&list.rail[to].id);
                self.active = None;
            }
            (Move::Up | Move::Down, Focus::List) => {
                let Some(at) = list.active else {
                    return Outcome::NotHeard;
                };
                self.active = Some(items[step(at, items.len(), key)].key());
                self.focus = Focus::List;
            }
            (Move::Return | Move::Right, Focus::Rail) => {
                if items.is_empty() {
                    return Outcome::NotHeard;
                }
                self.focus = Focus::List;
                self.active = None;
            }
            (Move::Left, Focus::List) if has_sides => {
                self.focus = Focus::Rail;
                self.active = None;
            }
            (Move::Return, Focus::List) => match list.active.map(|at| &items[at]) {
                Some(Item::Model { row, .. }) => {
                    return Outcome::Chosen {
                        provider: row.provider.clone(),
                        model: row.model.clone(),
                    };
                }
                Some(Item::Fold {
                    provider, is_open, ..
                }) => self.toggle(provider, *is_open),
                None => return Outcome::NotHeard,
            },
            (Move::Left | Move::Right, _) => return Outcome::NotHeard,
        }
        Outcome::Moved
    }
}

/// The models of one provider. `folds` has what the user opened or closed.
pub(super) fn models(offer: &Offer, provider: &Provider, folds: &BTreeMap<String, bool>) -> Pane {
    let label = provider.label.clone();
    match &provider.models {
        Models::Loading => return Pane::Loading(label),
        Models::Failed(why) => {
            return Pane::Failed {
                label,
                provider: provider.id.clone(),
                why: why.clone(),
            };
        }
        Models::Ready(_) => {}
    }
    let Parts { first, folded } = provider.parts();
    let model = |row: &Row| Item::Model {
        row: row.clone(),
        fold: None,
    };
    let mut items: Vec<_> = first.into_iter().map(model).collect();
    if let Some((why, folded)) = folded {
        // It is open from the start if the chosen model is in it.
        let has_chosen = || folded.iter().any(|row| offer.is_chosen(row));
        let is_open = folds.get(&provider.id).copied();
        let is_open = is_open.unwrap_or_else(has_chosen);
        items.push(Item::Fold {
            provider: provider.id.clone(),
            why,
            count: folded.len(),
            is_open,
        });
        if is_open {
            items.extend(folded.into_iter().map(model));
        }
    }
    Pane::Models(label, items)
}

pub(super) fn place_of_chosen(offer: &Offer, items: &[Item]) -> Option<usize> {
    items.iter().position(|item| match item {
        Item::Model { row, .. } => offer.is_chosen(row),
        Item::Fold { .. } => false,
    })
}

/// The next place, and the first after the last.
pub(super) fn step(at: usize, count: usize, key: Move) -> usize {
    match key {
        Move::Up => (at + count - 1) % count,
        _ => (at + 1) % count,
    }
}

/// Like the alphabet, whatever is a capital.
fn by_name(one: &str, other: &str) -> Ordering {
    let plain = one.to_lowercase().cmp(&other.to_lowercase());
    plain.then_with(|| other.cmp(one))
}

/// What fits best comes first, wherever it is. Of those that fit alike, the folded ones are last.
pub(super) fn find(offer: &Offer, search: &str) -> Pane {
    let wanted = Search::new(search);
    let mut found = Vec::new();
    for provider in &offer.providers {
        let Parts { first, folded } = provider.parts();
        let first = first.into_iter().map(|row| (row, None));
        let (why, folded) = folded.unzip();
        let folded = folded.into_iter().flatten().map(|row| (row, why));
        found.extend(first.chain(folded).filter_map(|(row, fold)| {
            let texts = [&*row.label, &*row.model, &*row.provider_label];
            let texts = texts.into_iter().chain(row.description.as_deref());
            let texts: Vec<_> = texts.map(Text::new).collect();
            Some((wanted.score(&texts, Leniency::SCATTERED)?, row, fold))
        }));
    }
    if found.is_empty() {
        return Pane::NothingFound(search.into());
    }
    found.sort_by(|(score, row, fold), (other_score, other, other_fold)| {
        let fits = score.cmp(other_score);
        let shows = fold.is_some().cmp(&other_fold.is_some());
        let named = || by_name(&row.label, &other.label);
        fits.then(shows).then_with(named)
    });
    let items = found.into_iter().map(|(_, row, fold)| Item::Model {
        row: row.clone(),
        fold,
    });
    Pane::Found(items.collect())
}
