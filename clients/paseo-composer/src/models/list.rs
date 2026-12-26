//! What is in the list now, and what the keys do in it.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use paseo_text_match::{Leniency, Search, Text};

use super::provider::{Fold, Models, Offer, Parts, Provider, Row};
use crate::profiles::Profile;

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

/// What can be open beside the rail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Profiles,
    /// The models of a provider.
    Provider(String),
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
    /// By its ID.
    Profile(String),
    CreateProfile,
}

/// What the user did in the list since it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    search: String,
    open: Place,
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
    Profile(Profile),
    /// Only if there are no profiles.
    CreateProfile,
}

impl Item {
    pub fn key(&self) -> Active {
        match self {
            Self::Model { row, .. } => Active::Model {
                provider: row.provider.clone(),
                model: row.model.clone(),
            },
            Self::Fold { provider, .. } => Active::Fold(provider.clone()),
            Self::Profile(profile) => Active::Profile(profile.id.clone()),
            Self::CreateProfile => Active::CreateProfile,
        }
    }
}

/// A line in the rail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    Profiles,
    Provider(Railed),
}

impl Entry {
    pub fn place(&self) -> Place {
        match self {
            Self::Profiles => Place::Profiles,
            Self::Provider(railed) => Place::Provider(railed.id.clone()),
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

/// What is beside the rail. Without a rail, the profiles are above all that there is to see of the
/// only provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pane {
    /// Those of one provider, with its name.
    Models(String, Vec<Item>),
    Loading {
        label: String,
        profiles: Vec<Item>,
    },
    Failed {
        label: String,
        provider: String,
        why: String,
        profiles: Vec<Item>,
    },
    Profiles(Vec<Item>),
    /// The profiles are before the models.
    Found(Vec<Item>),
    /// With what was searched for.
    NothingFound(String),
}

/// What is above some of the items if there are both profiles and models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heading {
    Profiles,
    /// With the name of the provider if they are all from that one.
    Models(Option<String>),
}

impl Pane {
    pub fn items(&self) -> &[Item] {
        match self {
            Self::Models(_, items)
            | Self::Loading {
                profiles: items, ..
            }
            | Self::Failed {
                profiles: items, ..
            }
            | Self::Profiles(items)
            | Self::Found(items) => items,
            Self::NothingFound(_) => &[],
        }
    }

    const fn provider(&self) -> Option<&String> {
        match self {
            Self::Models(label, _) | Self::Loading { label, .. } | Self::Failed { label, .. } => {
                Some(label)
            }
            Self::Profiles(_) | Self::Found(_) | Self::NothingFound(_) => None,
        }
    }

    /// Each with the place of the item that it is above. That is one more than there are if it is
    /// above none.
    pub fn headings(&self) -> Vec<(usize, Heading)> {
        let items = self.items();
        let profiles = items
            .iter()
            .take_while(|item| matches!(item, Item::Profile(_)));
        let profiles = profiles.count();
        if profiles == 0 || matches!(self, Self::Profiles(_)) {
            return Vec::new();
        }
        let label = self.provider().cloned();
        let has_models = label.is_some() || items.len() > profiles;
        let models = has_models.then_some((profiles, Heading::Models(label)));
        let first = (0, Heading::Profiles);
        [first].into_iter().chain(models).collect()
    }

    /// What the pane says above everything. Headings take the place of it.
    pub fn title(&self) -> Option<&str> {
        match self {
            Self::Profiles(_) => Some("Profiles"),
            _ if !self.headings().is_empty() => None,
            _ => self.provider().map(|label| &**label),
        }
    }
}

/// All that there is to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    /// Empty if there is only one provider.
    pub rail: Vec<Entry>,
    /// The place in the rail of what is to see.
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
    /// The profile with this ID.
    Applied(String),
    CreateProfile,
}

impl Item {
    /// What comes of it if the user takes it. `None` for a fold.
    pub(super) fn outcome(&self) -> Option<Outcome> {
        Some(match self {
            Self::Model { row, .. } => Outcome::Chosen {
                provider: row.provider.clone(),
                model: row.model.clone(),
            },
            Self::Fold { .. } => return None,
            Self::Profile(profile) => Outcome::Applied(profile.id.clone()),
            Self::CreateProfile => Outcome::CreateProfile,
        })
    }
}

impl List {
    /// Whose models are to see. `None` for the profiles and for a search.
    pub fn provider<'a>(&self, offer: &'a Offer) -> Option<&'a Provider> {
        self.pane.provider()?;
        match self.rail.get(self.open) {
            Some(Entry::Provider(railed)) => offer.find(&railed.id),
            Some(Entry::Profiles) => None,
            None => offer.providers.first(),
        }
    }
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
        let profiles = match self.profiles.as_ref().map(Vec::len) {
            None => 0,
            // The user can create one.
            Some(0) => 1,
            // With their heading and that of the provider.
            Some(count) => count + 2,
        };
        let rows = u16::try_from(rows + profiles).unwrap_or(u16::MAX);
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

    /// The same, unless the profiles are to see.
    fn place(&self) -> Place {
        let is_known = self.find(&self.provider).is_some();
        if !is_known && self.has_rail() && self.has_profiles() {
            return Place::Profiles;
        }
        let provider = self.opens_at().map(|provider| provider.id.clone());
        provider.map_or(Place::Profiles, Place::Provider)
    }

    pub fn has_profiles(&self) -> bool {
        self.profiles
            .as_ref()
            .is_some_and(|profiles| !profiles.is_empty())
    }

    /// The profiles, or a way to the first one.
    pub fn profile_items(&self) -> Vec<Item> {
        match self.profiles.as_deref() {
            None => Vec::new(),
            Some([]) if self.can_edit_profiles => vec![Item::CreateProfile],
            Some(profiles) => profiles.iter().cloned().map(Item::Profile).collect(),
        }
    }

    fn rail(&self) -> Vec<Entry> {
        if !self.has_rail() {
            return Vec::new();
        }
        let has_items = self.has_profiles() || self.can_edit_profiles;
        let profiles = self.profiles.as_ref().filter(|_| has_items);
        let profiles = profiles.map(|_| Entry::Profiles);
        let providers = self.ordered().into_iter().map(Entry::Provider);
        profiles.into_iter().chain(providers).collect()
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
        Self {
            search: String::new(),
            open: offer.place(),
            focus: Focus::default(),
            active: None,
            folds: BTreeMap::new(),
        }
    }

    pub fn search(&mut self, text: &str) {
        text.clone_into(&mut self.search);
        self.active = None;
    }

    /// Goes to something in the rail.
    pub fn open(&mut self, place: Place) {
        self.open = place;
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
        let open = rail.iter().position(|entry| entry.place() == self.open);
        let open = open.unwrap_or(0);
        let search = self.search.trim();
        let pane = if search.is_empty() {
            let shown = match rail.get(open) {
                Some(Entry::Profiles) => None,
                Some(Entry::Provider(railed)) => offer.find(&railed.id),
                None => offer.providers.first(),
            };
            match shown {
                Some(provider) if rail.is_empty() => alone(offer, provider, &self.folds),
                Some(provider) => models(offer, provider, &self.folds),
                None => Pane::Profiles(offer.profile_items()),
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
                self.open = list.rail[to].place();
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
                Some(Item::Fold {
                    provider, is_open, ..
                }) => self.toggle(provider, *is_open),
                Some(item) => return item.outcome().unwrap_or(Outcome::NotHeard),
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
        Models::Loading => {
            return Pane::Loading {
                label,
                profiles: Vec::new(),
            };
        }
        Models::Failed(why) => {
            return Pane::Failed {
                label,
                provider: provider.id.clone(),
                why: why.clone(),
                profiles: Vec::new(),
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

/// The same with the profiles, because there is no rail to have them.
fn alone(offer: &Offer, provider: &Provider, folds: &BTreeMap<String, bool>) -> Pane {
    let mut pane = models(offer, provider, folds);
    let profiles = offer.profile_items();
    match &mut pane {
        Pane::Models(_, items) if offer.has_profiles() => {
            items.splice(0..0, profiles);
        }
        Pane::Models(_, items) => items.extend(profiles),
        Pane::Loading { profiles: all, .. } | Pane::Failed { profiles: all, .. }
            if offer.has_profiles() =>
        {
            *all = profiles;
        }
        _ => {}
    }
    pane
}

pub(super) fn place_of_chosen(offer: &Offer, items: &[Item]) -> Option<usize> {
    items.iter().position(|item| match item {
        Item::Model { row, .. } => offer.is_chosen(row),
        Item::Fold { .. } | Item::Profile(_) | Item::CreateProfile => false,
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

fn find_profiles(offer: &Offer, search: &str) -> Vec<Item> {
    let profiles = offer.profiles.iter().flatten();
    let search = Search::new(search);
    let found = profiles.filter_map(|profile| {
        let texts = [&*profile.name, &*profile.summary].map(Text::new);
        Some((search.score(&texts, Leniency::SCATTERED)?, profile))
    });
    let mut found: Vec<_> = found.collect();
    found.sort_by(|(score, profile), (other_score, other)| {
        let fits = score.cmp(other_score);
        fits.then_with(|| by_name(&profile.name, &other.name))
    });
    let items = found.into_iter();
    items
        .map(|(_, profile)| Item::Profile(profile.clone()))
        .collect()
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
    let mut items = find_profiles(offer, search);
    if found.is_empty() && items.is_empty() {
        return Pane::NothingFound(search.into());
    }
    found.sort_by(|(score, row, fold), (other_score, other, other_fold)| {
        let fits = score.cmp(other_score);
        let shows = fold.is_some().cmp(&other_fold.is_some());
        let named = || by_name(&row.label, &other.label);
        fits.then(shows).then_with(named)
    });
    items.extend(found.into_iter().map(|(_, row, fold)| Item::Model {
        row: row.clone(),
        fold,
    }));
    Pane::Found(items)
}
