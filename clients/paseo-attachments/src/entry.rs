//! One attachment, in the terms that every view of it shares.

use std::collections::HashMap;

use paseo_client::chat::Picture;

use crate::files::file_type;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Tells it from the others of the message.
    pub key: String,
    pub lead: Lead,
    pub title: String,
    /// Behind the title, such as "CSV". Empty if there is none.
    pub label: String,
    /// More than the label says, such as where a file is.
    pub detail: Option<String>,
    pub kind: Kind,
    /// A press opens it.
    pub opens: bool,
    /// What a screen reader says of opening it.
    pub open_label: String,
    /// What a screen reader says of removing it. `None` once the message is sent.
    pub remove_label: Option<String>,
}

/// What is before the title.
#[derive(Debug, Clone, PartialEq)]
pub enum Lead {
    Glyph(Glyph),
    Picture(Source),
    /// It is on its way to the daemon.
    Loading,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    File,
    ChangeRequest,
    Issue,
    Review,
    Page,
}

/// Where a picture is.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Here(Picture),
    /// The daemon has it.
    Daemon(There),
    /// Its address, which starts with `http:` or `https:`.
    Web(String),
}

/// A file on the daemon's machine.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct There {
    /// Where to look for it, if the path is not a full one.
    pub folder: Option<String>,
    pub path: String,
}

impl There {
    /// `path` is a full one.
    pub fn at(path: impl Into<String>) -> Self {
        let path = path.into();
        Self { folder: None, path }
    }
}

/// What the summary counts it as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Picture,
    /// By its type.
    File(String),
    /// By its name.
    Other(String),
}

impl Kind {
    /// `otherwise` is the type of a file whose name does not tell it.
    pub(crate) fn of_file(name: &str, otherwise: &str) -> Self {
        let kind = file_type(name).unwrap_or_else(|| otherwise.into());
        if kind.is_empty() {
            Self::Other(name.into())
        } else {
            Self::File(kind)
        }
    }
}

impl Entry {
    /// A picture. It opens once it is here.
    pub fn picture(key: String, source: Source, name: Option<&str>, mime: &str) -> Self {
        let name = name.filter(|name| !name.is_empty());
        let label = name.and_then(file_type);
        let label = label.or_else(|| mime.split('/').nth(1).map(str::to_uppercase));
        Self {
            key,
            lead: Lead::Picture(source),
            title: name.unwrap_or("Image").into(),
            label: label.unwrap_or_default(),
            detail: None,
            kind: Kind::Picture,
            opens: true,
            open_label: "Open image attachment".into(),
            remove_label: None,
        }
    }

    /// Something with an icon, that opens nothing.
    pub(crate) fn plain(key: String, glyph: Glyph, title: &str, label: &str) -> Self {
        Self {
            key,
            lead: Lead::Glyph(glyph),
            title: title.into(),
            label: label.into(),
            detail: Some(label.into()),
            kind: Kind::Other(title.into()),
            opens: false,
            open_label: title.into(),
            remove_label: None,
        }
    }

    /// Whether it has something to tell that is not on its chip.
    pub fn tells_more(&self) -> bool {
        let detail = self.detail.as_deref().unwrap_or_default();
        !self.opens && !detail.is_empty() && detail != self.label
    }

    /// What the list says below the title. A file at the top has its name for a path.
    pub fn below(&self) -> &str {
        let detail = self.detail.as_deref();
        let detail = detail.filter(|detail| !detail.is_empty() && *detail != self.title);
        detail.unwrap_or(&self.label)
    }
}

/// How many there are, in words.
pub fn count(entries: &[Entry]) -> String {
    match entries.len() {
        1 => "1 attachment".into(),
        many => format!("{many} attachments"),
    }
}

/// Which ones there are, such as "1 image, 4 CSV, Notes", in the order in which each kind comes.
pub fn kinds(entries: &[Entry]) -> String {
    let mut counts: Vec<(&Kind, usize)> = vec![];
    for Entry { kind, .. } in entries {
        match counts.iter_mut().find(|(known, _)| *known == kind) {
            Some((_, count)) => *count += 1,
            None => counts.push((kind, 1)),
        }
    }
    let parts = counts.into_iter().map(|(kind, count)| match kind {
        Kind::Picture if count == 1 => "1 image".into(),
        Kind::Picture => format!("{count} images"),
        Kind::File(kind) => format!("{count} {kind}"),
        Kind::Other(name) => name.clone(),
    });
    parts.collect::<Vec<_>>().join(", ")
}

/// What the chips are called. Two with the same title would look the same, so they say more.
pub fn names(entries: &[Entry]) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for entry in entries {
        *counts.entry(&entry.title).or_default() += 1;
    }
    let name = |entry: &Entry| {
        let Entry { title, label, .. } = entry;
        let detail = entry.detail.as_ref();
        let detail = detail.filter(|detail| !detail.is_empty() && *detail != label);
        match detail {
            Some(detail) if counts[&**title] > 1 && detail.contains(&**title) => detail.clone(),
            Some(detail) if counts[&**title] > 1 => format!("{title} · {detail}"),
            _ => title.clone(),
        }
    };
    entries.iter().map(name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, path: &str) -> Entry {
        Entry {
            detail: Some(path.into()),
            kind: Kind::of_file(name, ""),
            ..Entry::plain(path.into(), Glyph::File, name, "TS")
        }
    }

    fn picture(name: Option<&str>) -> Entry {
        let source = Source::Daemon(There::at("/a"));
        Entry::picture("a".into(), source, name, "image/png")
    }

    /// The first ones are those of Paseo's own test.
    #[test]
    fn the_summary_counts_pictures_and_types_and_names_the_rest() {
        let note = Entry::plain("n".into(), Glyph::File, "Typed by Sam", "Text");
        let all = [
            picture(None),
            file("a.csv", "a.csv"),
            file("b.csv", "b.csv"),
            note,
            file("Makefile", "Makefile"),
        ];
        assert_eq!(kinds(&all), "1 image, 2 CSV, Typed by Sam, Makefile");
        assert_eq!(kinds(&[picture(None), picture(Some("x.png"))]), "2 images");
        assert_eq!(count(&all), "5 attachments");
    }

    #[test]
    fn chips_with_the_same_title_say_more() {
        let all = [
            file("index.ts", "src/a/index.ts"),
            file("index.ts", "lines 3-4"),
            file("app.ts", "src/app.ts"),
            picture(Some("index.ts")),
        ];
        assert_eq!(
            names(&all),
            [
                "src/a/index.ts",
                "index.ts · lines 3-4",
                "app.ts",
                "index.ts"
            ]
        );
    }

    #[test]
    fn a_picture_says_its_type() {
        let of = |name| {
            let Entry { title, label, .. } = picture(name);
            (title, label)
        };
        assert_eq!(of(None), ("Image".into(), "PNG".into()));
        assert_eq!(of(Some("")), ("Image".into(), "PNG".into()));
        assert_eq!(of(Some("a.jpg")), ("a.jpg".into(), "JPG".into()));
        assert_eq!(of(Some("shot")), ("shot".into(), "PNG".into()));
    }

    #[test]
    fn only_what_is_not_on_the_chip_is_worth_a_list() {
        assert!(file("app.ts", "src/app.ts").tells_more());
        assert!(!Entry::plain("n".into(), Glyph::File, "Notes", "Text").tells_more());
        assert!(!picture(None).tells_more());
        assert_eq!(file("app.ts", "app.ts").below(), "TS");
        assert_eq!(file("app.ts", "src/app.ts").below(), "src/app.ts");
    }
}
