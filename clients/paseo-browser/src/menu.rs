//! The menu that a page opens after a right click.

use paseo_browser_link::{Edit, Menu};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Separator,
    Entry {
        label: String,
        /// `None` if it cannot be chosen now.
        does: Option<Does>,
    },
}

/// What an entry of the menu does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    ReplaceWord(String),
    LearnWord(String),
    /// In the browser of the system.
    OpenLink(String),
    CopyLink(String),
    CopyImage(String),
    SaveImage(String),
    Edit(Edit),
}

impl Line {
    fn new(label: impl Into<String>, does: Does) -> Self {
        Self::Entry {
            label: label.into(),
            does: Some(does),
        }
    }

    fn when(self, is_possible: bool) -> Self {
        match self {
            Self::Entry { label, does } => Self::Entry {
                label,
                does: does.filter(|_| is_possible),
            },
            Self::Separator => Self::Separator,
        }
    }
}

fn is_web(link: &str) -> bool {
    link.starts_with("https://") || link.starts_with("http://")
}

/// In Paseo's order and with its words.
pub fn lines(menu: Menu) -> Vec<Line> {
    let mut lines = Vec::new();
    if let Some(wrong) = menu.word {
        if wrong.suggestions.is_empty() {
            lines.push(Line::Entry {
                label: "No suggestions".into(),
                does: None,
            });
        }
        let suggested = wrong.suggestions.into_iter();
        lines.extend(suggested.map(|word| Line::new(word.clone(), Does::ReplaceWord(word))));
        lines.push(Line::Separator);
        lines.push(Line::new("Add to Dictionary", Does::LearnWord(wrong.word)));
        lines.push(Line::Separator);
    }
    if let Some(link) = menu.link.filter(|link| is_web(link)) {
        lines.push(Line::new(
            "Open Link in Browser",
            Does::OpenLink(link.clone()),
        ));
        lines.push(Line::new("Copy Link Address", Does::CopyLink(link)));
        lines.push(Line::Separator);
    }
    if let Some(image) = menu.image {
        lines.push(Line::new("Copy Image", Does::CopyImage(image.clone())));
        lines.push(Line::new("Save Image As…", Does::SaveImage(image)));
        lines.push(Line::Separator);
    }
    let copy = Line::new("Copy", Does::Edit(Edit::Copy));
    match menu.writing {
        Some(writing) => {
            lines.push(Line::new("Cut", Does::Edit(Edit::Cut)).when(writing.can_cut));
            lines.push(copy.when(writing.can_copy));
        }
        None => lines.push(copy.when(menu.selected)),
    }
    lines.push(Line::new("Paste", Does::Edit(Edit::Paste)));
    lines.push(Line::Separator);
    lines.push(Line::new("Select All", Does::Edit(Edit::SelectAll)));
    lines
}

#[cfg(test)]
mod tests {
    use paseo_browser_link::{Writing, WrongWord};

    use super::*;

    /// The labels, with "-" for a line between them and brackets around what cannot be chosen.
    fn read(menu: Menu) -> String {
        let label = |line| match line {
            Line::Separator => "-".into(),
            Line::Entry { label, does: None } => format!("({label})"),
            Line::Entry { label, .. } => label,
        };
        let labels: Vec<_> = lines(menu).into_iter().map(label).collect();
        labels.join(", ")
    }

    #[test]
    fn it_offers_what_there_is_to_do() {
        assert_eq!(read(Menu::default()), "(Copy), Paste, -, Select All");
        let on_picture_in_link = Menu {
            link: Some("https://example.com/".into()),
            image: Some("data:image/png;base64,".into()),
            selected: true,
            ..Menu::default()
        };
        assert_eq!(
            read(on_picture_in_link),
            "Open Link in Browser, Copy Link Address, -, Copy Image, Save Image As…, -, Copy, Paste, -, Select All"
        );
        let on_mail = Menu {
            link: Some("mailto:someone@example.com".into()),
            ..Menu::default()
        };
        assert_eq!(read(on_mail), "(Copy), Paste, -, Select All");
    }

    #[test]
    fn it_helps_with_a_wrong_word() {
        let writing = Writing {
            can_cut: false,
            can_copy: true,
        };
        let wrong = |suggestions: &[&str]| Menu {
            word: Some(WrongWord {
                word: "helo".into(),
                suggestions: suggestions.iter().map(|word| (*word).into()).collect(),
            }),
            writing: Some(writing),
            ..Menu::default()
        };
        assert_eq!(
            read(wrong(&["hello", "help"])),
            "hello, help, -, Add to Dictionary, -, (Cut), Copy, Paste, -, Select All"
        );
        assert_eq!(
            read(wrong(&[])),
            "(No suggestions), -, Add to Dictionary, -, (Cut), Copy, Paste, -, Select All"
        );
    }
}
