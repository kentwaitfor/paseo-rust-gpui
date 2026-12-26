use std::rc::Rc;

use paseo_command_center::{Entry, Group, Look, Rank, Shown, Sublist, SublistName, Task};
use paseo_command_center_view::Glyph;

use crate::{Do, Paseo};

/// Entries that belong together.
pub struct Section {
    /// The part of the app that they are from. It makes their IDs different from those of the others.
    pub source: &'static str,
    pub name: &'static str,
    pub rank: Rank,
    pub title: Option<&'static str>,
}

/// An action in the making.
pub struct Made {
    pub id: String,
    pub rank: Rank,
    pub icon: Glyph,
    pub title: String,
    pub keywords: Vec<String>,
    pub shown: Shown,
    pub subtitle: Option<&'static str>,
    pub value: Option<String>,
    pub task: Task<Paseo>,
}

/// A value to choose, below the name of what has several.
pub struct Choice {
    pub id: String,
    pub path: Vec<String>,
    pub icon: Glyph,
    pub is_chosen: bool,
    pub does: Do,
}

pub fn words(text: &str) -> Vec<String> {
    text.split(' ').map(Into::into).collect()
}

/// `keywords` have spaces between them.
pub fn action(
    id: impl Into<String>,
    rank: Rank,
    icon: Glyph,
    title: impl Into<String>,
    keywords: &str,
    does: Do,
) -> Made {
    Made {
        id: id.into(),
        rank,
        icon,
        title: title.into(),
        keywords: words(keywords),
        shown: Shown::WhenTyped,
        subtitle: None,
        value: None,
        task: Task::Run(does),
    }
}

impl Made {
    pub fn always(self) -> Self {
        Self {
            shown: Shown::Always,
            ..self
        }
    }

    /// One finds it by this as a whole. It makes a difference, because the start of a text counts more.
    pub fn found_by(self, texts: &[&str]) -> Self {
        Self {
            keywords: texts.iter().map(|text| (*text).into()).collect(),
            ..self
        }
    }

    pub fn opens(
        self,
        name: SublistName,
        placeholder: &str,
        entries: Vec<Rc<Entry<Paseo>>>,
    ) -> Self {
        let list = Sublist {
            name,
            title: self.title.clone(),
            placeholder: placeholder.into(),
            entries,
        };
        Self {
            task: Task::Open(Rc::new(list)),
            ..self
        }
    }
}

impl Section {
    fn group(&self) -> Group {
        Group {
            rank: self.rank,
            name: self.name.into(),
        }
    }

    pub fn action(&self, made: Made) -> Rc<Entry<Paseo>> {
        Rc::new(Entry {
            id: format!("{}:{}", self.source, made.id),
            group: self.group(),
            rank: made.rank,
            keywords: made.keywords,
            shown: made.shown,
            look: Look::Action {
                section: self.title.map(Into::into),
                title: made.title,
                subtitle: made.subtitle.map(Into::into),
                value: made.value,
            },
            icon: Some(made.icon),
            task: made.task,
        })
    }

    pub fn choice(
        &self,
        rank: Rank,
        shown: Shown,
        keywords: Vec<String>,
        choice: Choice,
    ) -> Rc<Entry<Paseo>> {
        Rc::new(Entry {
            id: format!("{}:{}:{}", self.source, self.name, choice.id),
            group: self.group(),
            rank,
            keywords,
            shown,
            look: Look::Choice {
                path: choice.path,
                chosen: choice.is_chosen,
            },
            icon: Some(choice.icon),
            task: Task::Run(choice.does),
        })
    }
}
