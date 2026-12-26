//! What a narrow window shows of the controls, where all of them are in a sheet. What can be set
//! with one press is on its first page, and a long list has a page of its own.

use super::{Controls, Highlight, Shape, ToggleOption};

/// A list with more choices is one to search, and not one to look over.
const MOST_IN_PLACE: usize = 7;
/// Longer names make a ragged row.
const LONGEST_PILL: usize = 12;
/// How many levels of thinking can be on a slider.
const ON_SLIDER: std::ops::RangeInclusive<usize> = 3..=8;

/// What a choice is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Thinking,
    /// An option of the provider, by its key.
    Option(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
}

/// Something of which one is chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub subject: Subject,
    pub title: String,
    pub icon: Option<String>,
    pub highlight: Option<Highlight>,
    pub picks: Vec<Pick>,
    pub chosen: Option<String>,
}

impl Selection {
    /// The place of what is chosen.
    pub fn chosen(&self) -> Option<usize> {
        let chosen = self.chosen.as_ref()?;
        self.picks.iter().position(|pick| pick.id == *chosen)
    }

    /// What is chosen, for people.
    pub fn name(&self) -> &str {
        let chosen = self.chosen().map(|at| &self.picks[at].label);
        chosen.unwrap_or(&self.title)
    }

    fn layout(&self) -> Layout {
        if self.subject == Subject::Thinking && is_range(&self.picks) {
            return Layout::Slider;
        }
        if self.picks.len() > MOST_IN_PLACE {
            return Layout::Page;
        }
        let is_short = |pick: &Pick| {
            let label = pick.label.encode_utf16().count();
            !has_description(pick) && label <= LONGEST_PILL
        };
        match self.picks.iter().all(is_short) {
            true => Layout::Pills,
            false => Layout::List,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    Slider,
    Pills,
    List,
    Page,
}

/// A row in the card for all that needs only one line.
#[derive(Debug, Clone, PartialEq)]
pub enum HomeRow {
    Switch(ToggleOption),
    Opens(Selection),
}

/// A part of the first page.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Slider(Selection),
    Pills(Selection),
    List(Selection),
    Rows(Vec<HomeRow>),
    /// The modes, or the row that opens them.
    Modes {
        in_place: bool,
    },
}

/// What is to see in the sheet. Its pages change in place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Home,
    Models,
    /// A list that is too long for the first page.
    Picks(Subject),
    Modes,
}

/// What Escape does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escape {
    ClearSearch,
    GoHome,
    Close,
}

impl Page {
    /// Escape takes back one thing at a time.
    pub fn escape(&self, is_searching: bool) -> Escape {
        match (self, is_searching) {
            (Self::Home, _) => Escape::Close,
            (_, true) => Escape::ClearSearch,
            (_, false) => Escape::GoHome,
        }
    }
}

impl Controls {
    /// The level of thinking and the options that have a list.
    pub fn selections(&self) -> impl Iterator<Item = Selection> {
        let options = self.options.iter().filter_map(selection);
        self.thinking().into_iter().chain(options)
    }

    fn thinking(&self) -> Option<Selection> {
        let levels = &self.chosen.levels;
        let first = levels.first()?;
        let is_known = |id: &&String| levels.iter().any(|level| level.id == **id);
        let chosen = self.chosen.level.as_ref().filter(is_known);
        Some(Selection {
            subject: Subject::Thinking,
            title: "Thinking".into(),
            icon: None,
            highlight: None,
            picks: levels
                .iter()
                .map(|level| Pick {
                    id: level.id.clone(),
                    label: level.label.clone(),
                    description: None,
                })
                .collect(),
            chosen: Some(chosen.unwrap_or(&first.id).clone()),
        })
    }

    /// The first page below the model, from top to bottom.
    pub fn home(&self) -> Vec<Block> {
        let mut blocks = Vec::new();
        let mut rows = Vec::new();
        let thinking = self.thinking().map(HomeRow::Opens);
        let options = self.options.iter().filter_map(|option| match option {
            Shape::Toggle(option) => Some(HomeRow::Switch(option.clone())),
            Shape::Select(_) => selection(option).map(HomeRow::Opens),
        });
        for control in thinking.into_iter().chain(options) {
            let HomeRow::Opens(selection) = control else {
                rows.push(control);
                continue;
            };
            match selection.layout() {
                Layout::Slider => blocks.push(Block::Slider(selection)),
                Layout::Pills => blocks.push(Block::Pills(selection)),
                Layout::List => blocks.push(Block::List(selection)),
                Layout::Page => rows.push(HomeRow::Opens(selection)),
            }
        }
        if !rows.is_empty() {
            blocks.push(Block::Rows(rows));
        }
        if !self.modes.is_empty() {
            blocks.push(Block::Modes {
                in_place: self.modes.len() <= MOST_IN_PLACE,
            });
        }
        blocks
    }
}

fn selection(option: &Shape) -> Option<Selection> {
    let Shape::Select(own) = option else {
        return None;
    };
    let picks = own.choices.iter().map(|choice| Pick {
        id: choice.value.clone(),
        label: choice.label.clone(),
        description: choice.description.clone(),
    });
    Some(Selection {
        subject: Subject::Option(own.key.clone()),
        title: own.label.clone(),
        icon: own.icon.clone(),
        highlight: option.highlight(),
        picks: picks.collect(),
        chosen: own.chosen.clone(),
    })
}

fn has_description(pick: &Pick) -> bool {
    pick.description
        .as_ref()
        .is_some_and(|text| !text.is_empty())
}

/// Whether each of the levels is more than the one before.
fn is_range(picks: &[Pick]) -> bool {
    if !ON_SLIDER.contains(&picks.len()) || picks.iter().any(has_description) {
        return false;
    }
    let grows = |of: fn(&str) -> Option<f64>| {
        let sizes = picks.iter().map(|pick| of(&pick.id).or(of(&pick.label)));
        let sizes: Option<Vec<_>> = sizes.collect();
        sizes.is_some_and(|sizes| sizes.is_sorted_by(|one, next| one < next))
    };
    grows(effort) || grows(budget)
}

fn plain(name: &str) -> String {
    let is_part = |letter: &char| !letter.is_whitespace() && !matches!(letter, '_' | '-');
    name.to_lowercase().chars().filter(is_part).collect()
}

/// How much a level with a usual name thinks.
fn effort(name: &str) -> Option<f64> {
    Some(match &*plain(name) {
        "auto" => 0.,
        "none" | "off" | "disabled" => 1.,
        "minimal" | "min" | "light" => 2.,
        "low" => 3.,
        "medium" | "med" | "balanced" | "normal" | "default" => 4.,
        "high" | "deep" => 5.,
        "xhigh" | "extrahigh" | "veryhigh" => 6.,
        "max" | "maximum" | "extreme" | "ultra" => 7.,
        _ => return None,
    })
}

/// How much a level may think that is called by a number, such as `16k tokens`.
fn budget(name: &str) -> Option<f64> {
    let name = plain(name);
    let short = name.strip_suffix("tokens").or(name.strip_suffix("token"));
    let name = short.unwrap_or(&name).replace(',', "");
    if matches!(&*name, "off" | "none" | "disabled") {
        return Some(0.);
    }
    let (digits, times) = match name.strip_suffix(['k', 'm']) {
        Some(digits) if name.ends_with('k') => (digits, 1e3),
        Some(digits) => (digits, 1e6),
        None => (&*name, 1.),
    };
    let is_number =
        |part: &str| !part.is_empty() && part.bytes().all(|letter| letter.is_ascii_digit());
    let (whole, part) = digits.split_once('.').unwrap_or((digits, "0"));
    let size: f64 = digits.parse().ok()?;
    (is_number(whole) && is_number(part)).then_some(size * times)
}

/// These are Paseo's own cases, from `sheet-control-layout.test.ts`.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::controls::{Chosen, Level, Mode, ModeSign, SelectOption};

    fn picks(labels: &[&str]) -> Vec<Pick> {
        let pick = |label: &&str| Pick {
            id: label.to_lowercase(),
            label: (*label).into(),
            description: None,
        };
        labels.iter().map(pick).collect()
    }

    fn select(subject: Subject, labels: &[&str]) -> Selection {
        Selection {
            subject,
            title: "Title".into(),
            icon: None,
            highlight: None,
            picks: picks(labels),
            chosen: None,
        }
    }

    const EIGHT: [&str; 8] = [
        "Auto", "Off", "Minimal", "Low", "Medium", "High", "XHigh", "Max",
    ];

    #[test]
    fn levels_that_grow_are_a_range() {
        let is_range = |labels: &[&str]| is_range(&picks(labels));
        assert!(is_range(&["Low", "Medium", "High", "Extra high", "Max"]));
        assert!(is_range(&[
            "None", "Minimal", "Low", "Medium", "High", "XHigh"
        ]));
        assert!(is_range(&EIGHT));
        assert!(is_range(&["Off", "1k", "4k", "16k", "32k"]));
        assert!(is_range(&["0", "1024", "4096", "16384"]));
        assert!(is_range(&["Off", "1.5k", "4,096 tokens", "1M"]));
        assert!(!is_range(&["Off", "On"]));
        assert!(!is_range(&["High", "Low", "Medium"]));
        assert!(!is_range(&["Bespoke", "Fast CoT", "Tree Search"]));
        assert!(!is_range(&["1", "1e3", "2e3"]));
        assert!(!is_range(&["Max", "Max", "Ultra"]));
    }

    #[test]
    fn choices_look_as_there_is_room_for_them() {
        let option = || Subject::Option("own".into());
        let layout = |subject, labels: &[&str]| select(subject, labels).layout();
        assert_eq!(layout(Subject::Thinking, &EIGHT), Layout::Slider);
        assert_eq!(layout(Subject::Thinking, &["Off", "On"]), Layout::Pills);
        let own = ["Bespoke", "Fast", "Deep"];
        assert_eq!(layout(Subject::Thinking, &own), Layout::Pills);
        let levels = ["Low", "Medium", "High"];
        assert_eq!(layout(option(), &levels), Layout::Pills);
        let long = ["Default", "Accept file edits"];
        assert_eq!(layout(option(), &long), Layout::List);
        let mut described = select(option(), &["Normal", "Fast"]);
        described.picks[1].description = Some("Costs more".into());
        assert_eq!(described.layout(), Layout::List);
        let eight = ["A", "B", "C", "D", "E", "F", "G", "H"];
        assert_eq!(layout(option(), &eight[..7]), Layout::Pills);
        assert_eq!(layout(option(), &eight), Layout::Page);
    }

    fn option(key: &str, labels: &[&str]) -> Shape {
        let choices = picks(labels).into_iter().map(|pick| {
            let choice = serde_json::json!({ "value": pick.id, "label": pick.label });
            serde_json::from_value(choice).unwrap()
        });
        Shape::Select(SelectOption {
            key: key.into(),
            label: key.into(),
            icon: None,
            tooltip: String::new(),
            chosen: None,
            choices: choices.collect(),
            is_icon: false,
            is_changed: false,
        })
    }

    fn modes(count: usize) -> Vec<Mode> {
        let mode = |at: usize| Mode {
            only_plans: false,
            id: at.to_string(),
            label: at.to_string(),
            description: None,
            sign: ModeSign::Robot,
            is_unattended: false,
        };
        (0..count).map(mode).collect()
    }

    #[test]
    fn the_first_page_goes_from_thinking_to_the_mode() {
        let plan = ToggleOption {
            key: "plan".into(),
            label: "Plan".into(),
            icon: None,
            tooltip: String::new(),
            is_on: false,
        };
        let level = |label: &&str| Level {
            id: label.to_lowercase(),
            label: (*label).into(),
        };
        let controls = Controls {
            chosen: Chosen {
                levels: ["Off", "Low", "High"].iter().map(level).collect(),
                ..Chosen::default()
            },
            options: vec![
                Shape::Toggle(plan.clone()),
                option("speed", &["Normal", "Flex", "Fast"]),
                option("branch", &["A", "B", "C", "D", "E", "F", "G", "H"]),
            ],
            modes: modes(3),
            ..Controls::default()
        };
        let blocks = controls.home();
        let [
            Block::Slider(thinking),
            Block::Pills(speed),
            Block::Rows(rows),
            Block::Modes { in_place: true },
        ] = &blocks[..]
        else {
            panic!("{blocks:?}");
        };
        assert_eq!((thinking.chosen(), thinking.name()), (Some(0), "Off"));
        assert_eq!((speed.chosen(), speed.name()), (None, "speed"));
        assert_eq!(rows[0], HomeRow::Switch(plan));
        assert!(matches!(&rows[1], HomeRow::Opens(own) if own.title == "branch"));
        assert_eq!(controls.selections().count(), 3);
    }

    #[test]
    fn escape_takes_back_one_thing_at_a_time() {
        assert_eq!(Page::Models.escape(true), Escape::ClearSearch);
        assert_eq!(Page::Models.escape(false), Escape::GoHome);
        assert_eq!(Page::Picks(Subject::Thinking).escape(false), Escape::GoHome);
        assert_eq!(Page::Home.escape(false), Escape::Close);
    }

    #[test]
    fn many_modes_have_a_page() {
        let controls = Controls {
            modes: modes(8),
            ..Controls::default()
        };
        assert_eq!(controls.home(), [Block::Modes { in_place: false }]);
        assert_eq!(Controls::default().home(), []);
    }
}
