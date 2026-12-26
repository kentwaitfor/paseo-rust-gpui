//! A file that is open: how its content is shown, and what of it.

/// What the daemon found in a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    Text,
    Image,
    Binary,
}

/// The view that shows a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    /// Shows the finished page, or its source.
    Page(Page),
    Picture,
    Source,
}

/// What can be read as a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Markdown,
    Html,
}

impl Viewer {
    /// `None` if there is no view for the file.
    pub fn of(path: &str, content: Content) -> Option<Self> {
        let name = path.trim().rsplit(['/', '\\']).next().unwrap_or_default();
        let extension = name.rsplit_once('.').map(|(_, extension)| extension);
        let extension = extension.unwrap_or_default().to_lowercase();
        match (content, extension.as_str()) {
            (Content::Text, "md" | "markdown") => Some(Self::Page(Page::Markdown)),
            (Content::Text, "html" | "htm") => Some(Self::Page(Page::Html)),
            (Content::Text, _) => Some(Self::Source),
            (Content::Image, "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg") => {
                Some(Self::Picture)
            }
            (Content::Image | Content::Binary, _) => None,
        }
    }
}

/// Where a file is read, which decides how much of it can be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    /// Also a browser.
    Computer,
    /// An app on a phone.
    Phone,
}

/// How the source of a text is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// In the editor.
    Editable,
    Colored,
    Plain,
    /// Not at all.
    TooLarge,
}

const MEGABYTE: u64 = 1024 * 1024;
/// The daemon does not write larger files.
const EDITABLE: u64 = MEGABYTE;

impl Reader {
    /// `size` is in bytes.
    pub fn source(self, size: u64) -> Source {
        let (colored, plain) = match self {
            Self::Computer => (10 * MEGABYTE, 50 * MEGABYTE),
            Self::Phone => (MEGABYTE, 10 * MEGABYTE),
        };
        if self == Self::Computer && size <= EDITABLE {
            Source::Editable
        } else if size <= colored {
            Source::Colored
        } else if size <= plain {
            Source::Plain
        } else {
            Source::TooLarge
        }
    }

    /// The size of the largest text that is worth reading.
    pub fn most(self) -> u64 {
        match self {
            Self::Computer => 50 * MEGABYTE,
            Self::Phone => 10 * MEGABYTE,
        }
    }
}

/// A size as people read it.
pub fn size_text(bytes: u64) -> String {
    let in_units = |unit: u64| bytes as f64 / unit as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < MEGABYTE {
        format!("{} KB", with_tenth(in_units(1024)))
    } else {
        format!("{} MB", with_tenth(in_units(MEGABYTE)))
    }
}

/// Rounds halves up, as JavaScript does, where Rust goes to the even one.
fn with_tenth(number: f64) -> String {
    let tenths = (number * 10. + 0.5).floor();
    format!("{:.1}", tenths / 10.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_decides_about_the_view() {
        let of = Viewer::of;
        assert_eq!(
            of("a/README.MD", Content::Text),
            Some(Viewer::Page(Page::Markdown))
        );
        assert_eq!(
            of("a\\index.htm", Content::Text),
            Some(Viewer::Page(Page::Html))
        );
        assert_eq!(of("md", Content::Text), Some(Viewer::Source));
        assert_eq!(of("photo.JPG", Content::Image), Some(Viewer::Picture));
        assert_eq!(of("photo.bmp", Content::Image), None);
        assert_eq!(of("notes.md", Content::Binary), None);
    }

    #[test]
    fn large_files_are_shown_plainly_or_not_at_all() {
        let kinds = |reader: Reader| {
            [1, 10, 50].map(|size: u64| {
                [
                    reader.source(size * MEGABYTE),
                    reader.source(size * MEGABYTE + 1),
                ]
            })
        };
        use Source::{Colored, Editable, Plain, TooLarge};
        assert_eq!(
            kinds(Reader::Computer),
            [[Editable, Colored], [Colored, Plain], [Plain, TooLarge]]
        );
        assert_eq!(
            kinds(Reader::Phone),
            [[Colored, Plain], [Plain, TooLarge], [TooLarge, TooLarge]]
        );
    }

    #[test]
    fn sizes_have_the_unit_that_fits() {
        assert_eq!(size_text(1023), "1023 B");
        assert_eq!(size_text(1280), "1.3 KB");
        assert_eq!(size_text(3000), "2.9 KB");
        assert_eq!(size_text(1_149_500), "1.1 MB");
    }
}
