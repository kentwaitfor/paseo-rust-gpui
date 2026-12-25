//! The models of a narrow window: the providers are below each other, and one of them at most is
//! open. A search goes through the models of all.

use std::collections::BTreeMap;

use super::list::{Active, Item, Move, Outcome, Pane, Railed, find, models, place_of_chosen, step};
use super::provider::Offer;

/// What the user did since the page opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackState {
    search: String,
    open: Option<String>,
    /// Where the user went with the keys.
    active: Option<Active>,
    /// The folds that the user opened or closed, by the providers.
    folds: BTreeMap<String, bool>,
}

/// All that there is to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    pub providers: Vec<Railed>,
    /// The place of the one that is open. A search leaves it as it is.
    pub open: Option<usize>,
    /// What the open one has, or what was found.
    pub pane: Option<Pane>,
    /// The place in the pane.
    pub active: Option<usize>,
    /// The place in the pane of the chosen model, unless this is a search.
    pub chosen: Option<usize>,
}

impl Stack {
    /// One that is alone cannot be closed.
    pub const fn is_alone(&self) -> bool {
        self.providers.len() == 1
    }

    pub const fn is_search(&self) -> bool {
        matches!(self.pane, Some(Pane::Found(_) | Pane::NothingFound(_)))
    }

    pub fn items(&self) -> &[Item] {
        self.pane.as_ref().map_or(&[], Pane::items)
    }
}

impl StackState {
    pub fn new(offer: &Offer) -> Self {
        Self {
            search: String::new(),
            open: offer.opens_at().map(|provider| provider.id.clone()),
            active: None,
            folds: BTreeMap::new(),
        }
    }

    pub fn search(&mut self, text: &str) {
        text.clone_into(&mut self.search);
        self.active = None;
    }

    pub fn is_searching(&self) -> bool {
        !self.search.trim().is_empty()
    }

    /// Opens a provider in place of the open one, or closes it.
    pub fn toggle(&mut self, provider: &str) {
        let is_open = self.open.as_deref() == Some(provider);
        self.open = (!is_open).then(|| provider.into());
        self.active = None;
    }

    /// Opens or closes the fold of a provider.
    pub fn toggle_fold(&mut self, provider: &str, is_open: bool) {
        self.folds.insert(provider.into(), !is_open);
    }

    /// With `types`, the user has the keys at hand, and Return takes the first that was found.
    pub fn stack(&self, offer: &Offer, types: bool) -> Stack {
        let providers = offer.ordered();
        let place = |id: &String| providers.iter().position(|provider| provider.id == *id);
        let open = match &self.open {
            None if providers.len() > 1 => None,
            open => {
                let first = (!providers.is_empty()).then_some(0);
                open.as_ref().and_then(place).or(first)
            }
        };
        let is_search = self.is_searching() && !providers.is_empty();
        let pane = if is_search {
            Some(find(offer, self.search.trim()))
        } else {
            let open = open.and_then(|open| offer.find(&providers[open].id));
            open.map(|provider| models(offer, provider, &self.folds))
        };
        let items = pane.as_ref().map_or(&[][..], Pane::items);
        let gone_to = self.active.as_ref();
        let gone_to = gone_to.and_then(|key| items.iter().position(|item| item.key() == *key));
        let first = (is_search && types && !items.is_empty()).then_some(0);
        let active = gone_to.or(first);
        let chosen = (!is_search).then(|| place_of_chosen(offer, items));
        Stack {
            open,
            active,
            chosen: chosen.flatten(),
            providers,
            pane,
        }
    }

    /// The arrows go up and down only.
    pub fn press(&mut self, offer: &Offer, types: bool, key: Move) -> Outcome {
        let stack = self.stack(offer, types);
        let items = stack.items();
        if items.is_empty() {
            return Outcome::NotHeard;
        }
        match key {
            Move::Up | Move::Down => {
                let to = match (stack.active.or(stack.chosen), key) {
                    (Some(at), _) => step(at, items.len(), key),
                    (None, Move::Up) => items.len() - 1,
                    (None, _) => 0,
                };
                self.active = Some(items[to].key());
                Outcome::Moved
            }
            Move::Return => {
                let first = stack.is_search().then_some(0);
                match stack.active.or(first).map(|at| &items[at]) {
                    Some(Item::Model { row, .. }) => Outcome::Chosen {
                        provider: row.provider.clone(),
                        model: row.model.clone(),
                    },
                    Some(Item::Fold {
                        provider, is_open, ..
                    }) => {
                        self.toggle_fold(provider, *is_open);
                        Outcome::Moved
                    }
                    None => Outcome::NotHeard,
                }
            }
            Move::Left | Move::Right => Outcome::NotHeard,
        }
    }
}
