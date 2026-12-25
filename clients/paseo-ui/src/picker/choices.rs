//! What can be picked, and what is left of it while somebody searches.

use std::cmp::Ordering;

use gpui::SharedString;
use paseo_text_match::{Leniency, Score, Search, Text};

use crate::icon::Icon;
use crate::names::Name;
use crate::shortcuts::KeyHint;

/// One thing to pick, which stands for the value `T`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice<T> {
    pub value: T,
    pub label: SharedString,
    pub description: Option<SharedString>,
    pub icon: Option<Icon>,
    /// Its icon says nothing new, and is small and muted.
    pub has_quiet_icon: bool,
    /// Its icon is muted, and as large as others.
    pub has_muted_icon: bool,
    /// Nobody sees it, but a search finds it as well as the label.
    pub id: Option<SharedString>,
    /// Nobody sees it, and a search finds it like the description.
    pub also_found_by: Option<SharedString>,
    /// It stays above the others, behind a line.
    pub is_pinned: bool,
    /// It has a check mark, also if it is not what is picked now.
    pub is_checked: bool,
    /// Muted and before the label, such as the number of a pull request.
    pub prefix: Option<SharedString>,
    /// Small and muted at the end of its row.
    pub note: Option<SharedString>,
    /// The keys that do the same, at the end of its row.
    pub shortcut: Option<KeyHint>,
    /// What tests call it, instead of its place in the list.
    pub name: Option<Name>,
    /// What a screen reader says instead of the label.
    pub spoken: Option<SharedString>,
}

impl<T> Choice<T> {
    pub fn new(value: T, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
            description: None,
            icon: None,
            has_quiet_icon: false,
            has_muted_icon: false,
            id: None,
            also_found_by: None,
            is_pinned: false,
            is_checked: false,
            prefix: None,
            note: None,
            shortcut: None,
            name: None,
            spoken: None,
        }
    }

    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    #[must_use]
    pub fn quiet_icon(mut self, icon: Icon) -> Self {
        self.has_quiet_icon = true;
        self.icon(icon)
    }

    #[must_use]
    pub fn muted_icon(mut self, icon: Icon) -> Self {
        self.has_muted_icon = true;
        self.icon(icon)
    }

    #[must_use]
    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = Some(id.into());
        self
    }

    #[must_use]
    pub fn also_found_by(mut self, text: impl Into<SharedString>) -> Self {
        self.also_found_by = Some(text.into());
        self
    }

    #[must_use]
    pub fn pinned(mut self) -> Self {
        self.is_pinned = true;
        self
    }

    #[must_use]
    pub const fn checked(mut self, is_checked: bool) -> Self {
        self.is_checked = is_checked;
        self
    }

    #[must_use]
    pub fn prefix(mut self, prefix: impl Into<SharedString>) -> Self {
        self.prefix = Some(prefix.into());
        self
    }

    #[must_use]
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    #[must_use]
    pub fn shortcut(mut self, shortcut: impl Into<KeyHint>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    #[must_use]
    pub fn named(mut self, name: Name) -> Self {
        self.name = Some(name);
        self
    }

    #[must_use]
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }

    fn score(&self, search: &Search) -> Option<Score> {
        let text = |text: &Option<SharedString>| text.as_deref().map(Text::new);
        let mut texts = vec![Text::new(&self.label)];
        texts.extend(text(&self.id));
        let own = search.score(&texts, Leniency::SCATTERED);
        own.or_else(|| {
            let also = text(&self.also_found_by);
            if also.is_none() {
                texts.clear();
            }
            texts.extend(text(&self.description).into_iter().chain(also));
            let more = search.score(&texts, Leniency::SCATTERED);
            more.map(Score::behind)
        })
    }
}

/// How a search changes the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finds {
    /// What fits best comes first.
    BestFirst,
    /// Only labels that contain the text, and they keep their order. Paseo does this for modes.
    InOrder,
    /// Whoever hears of [`Searched`](super::Searched) searches, and shows other choices then.
    Elsewhere,
}

impl Finds {
    /// The numbers of the choices that are shown, in their order.
    pub(super) fn among<T>(self, choices: &[Choice<T>], search: &str) -> Vec<usize> {
        let search = search.trim();
        if search.is_empty() {
            return (0..choices.len()).collect();
        }
        let choices = choices.iter().enumerate();
        match self {
            Self::Elsewhere => choices.map(|(index, _)| index).collect(),
            Self::InOrder => {
                let search = search.to_lowercase();
                let fits = |choice: &Choice<T>| choice.label.to_lowercase().contains(&search);
                let found = choices.filter(|(_, choice)| fits(choice));
                found.map(|(index, _)| index).collect()
            }
            Self::BestFirst => {
                let search = Search::new(search);
                let mut found: Vec<_> = choices
                    .filter_map(|(index, choice)| Some((index, choice, choice.score(&search)?)))
                    .collect();
                found.sort_by(|(_, one, one_score), (_, two, two_score)| {
                    let pinned = two.is_pinned.cmp(&one.is_pinned);
                    let score = pinned.then_with(|| one_score.cmp(two_score));
                    score.then_with(|| by_name(&one.label, &two.label))
                });
                found.into_iter().map(|(index, ..)| index).collect()
            }
        }
    }
}

/// Signs, then digits, then letters, and a small letter before its capital only if nothing else
/// differs. JavaScript sorts names like this.
fn by_name(one: &str, two: &str) -> Ordering {
    let letters = |text: &str| -> Vec<(bool, char)> {
        let lower = text.chars().flat_map(char::to_lowercase);
        lower
            .map(|letter| (letter.is_alphanumeric(), letter))
            .collect()
    };
    let capitals = |text: &str| -> Vec<bool> { text.chars().map(char::is_uppercase).collect() };
    let same = || capitals(one).cmp(&capitals(two));
    letters(one).cmp(&letters(two)).then_with(same)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(finds: Finds, labels: &[&str], search: &str) -> Vec<String> {
        let choices: Vec<_> = labels
            .iter()
            .map(|label| Choice::new((), label.to_string()))
            .collect();
        let shown = finds.among(&choices, search);
        let labels = shown
            .into_iter()
            .map(|index| choices[index].label.to_string());
        labels.collect()
    }

    /// The original's order for the same labels.
    #[test]
    fn what_fits_best_comes_first() {
        let labels = [
            "Label as Design",
            "remain",
            "mainline",
            "feature/main",
            "main",
            "m-a-i-n",
            "domain main",
            "Mainly",
        ];
        let expected = [
            "main",
            "domain main",
            "feature/main",
            "mainline",
            "Mainly",
            "remain",
            "m-a-i-n",
        ];
        assert_eq!(found(Finds::BestFirst, &labels, " main "), expected);
        assert_eq!(found(Finds::BestFirst, &labels, "labdes"), [""; 0]);
        assert_eq!(
            found(Finds::BestFirst, &labels, "lab des"),
            ["Label as Design"]
        );
    }

    #[test]
    fn modes_keep_their_order() {
        let labels = ["Plan", "Accept edits", "Bypass", "Default"];
        assert_eq!(found(Finds::InOrder, &labels, "A"), labels);
        assert_eq!(found(Finds::InOrder, &labels, "ed"), ["Accept edits"]);
        assert_eq!(found(Finds::InOrder, &labels, "aedit"), [""; 0]);
    }

    #[test]
    fn a_description_counts_less_and_pinned_ones_stay_above() {
        let choices = [
            Choice::new(1, "Fast").description("deep"),
            Choice::new(2, "xdxexexp"),
            Choice::new(3, "None").id("deep-none"),
            Choice::new(4, "a deep one").pinned(),
            Choice::new(5, "Slow").also_found_by("not so deep"),
        ];
        assert_eq!(Finds::BestFirst.among(&choices, "deep"), [3, 2, 1, 0, 4]);
        assert_eq!(Finds::BestFirst.among(&choices, "slow deep"), [4]);
    }
}
