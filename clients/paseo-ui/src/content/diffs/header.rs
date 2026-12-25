//! What fits into the bar with a file's name.

use paseo_content::diff::{Change, File, compact};

use super::super::face::{Face, Fonts};

pub(super) const HEIGHT: f32 = paseo_content::diff::HEADER as f32;
/// Without the line below it.
pub(super) const CONTENT: f32 = 28.;
const LEFT: f32 = 12.;
const RIGHT: f32 = 8.;
const GAP: f32 = 4.;
/// Between the counts and the icon.
const ICON_GAP: f32 = 8.;
pub(super) const ICON: f32 = 14.;
const ELLIPSIS: &str = "…";

/// A text, and where it starts.
pub(super) struct Part {
    pub text: String,
    pub x: f32,
}

pub(super) struct Header {
    pub name: Part,
    pub folder: Part,
    pub additions: Part,
    pub deletions: Part,
    pub icon: f32,
}

impl Header {
    pub fn new(file: &File, width: f32, name: Face, count: Face, fonts: &Fonts) -> Self {
        let measure = |text: &str, face| f32::from(fonts.shape(text, face).width);
        let icon = width - RIGHT - ICON;
        let additions = format!("+{}", compact(file.additions));
        let deletions = format!("-{}", compact(file.deletions));
        let added = measure(&additions, count);
        let counts = icon - ICON_GAP - added - GAP - measure(&deletions, count);
        let (folder, file_name) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
        let room = (counts - LEFT).max(0.);
        let file_name = fitting(file_name, room, |text| measure(text, name));
        let x = LEFT + measure(&file_name, name) + GAP;
        let folder = fitting(folder, LEFT + room - x, |text| measure(text, name));
        Self {
            name: Part {
                text: file_name,
                x: LEFT,
            },
            folder: Part { text: folder, x },
            additions: Part {
                text: additions,
                x: counts,
            },
            deletions: Part {
                text: deletions,
                x: counts + added + GAP,
            },
            icon,
        }
    }

    /// What a screen reader says.
    pub fn label(file: &File) -> String {
        let [additions, deletions] = [file.additions, file.deletions].map(compact);
        format!("{}, +{additions}, -{deletions}", file.path)
    }
}

/// The text, or as much of its start as fits.
fn fitting(text: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= room {
        return text.to_owned();
    }
    if width(ELLIPSIS) > room {
        return String::new();
    }
    let ends: Vec<_> = text.char_indices().map(|(at, _)| at).collect();
    let cut = |count: usize| format!("{}{ELLIPSIS}", &text[..ends[count]]);
    let fitting = |count: &usize| width(&cut(*count)) <= room;
    let counts: Vec<_> = (0..ends.len()).collect();
    cut(counts.partition_point(fitting).saturating_sub(1))
}

/// Lucide's icons of changed files, with the smaller dot that Paseo draws.
pub(super) fn icon(change: Change) -> (&'static str, String) {
    let (name, sign) = match change {
        Change::Added => ("diff-added", "M8 12h8M12 8v8"),
        Change::Deleted => ("diff-deleted", "M8 12h8"),
        Change::Modified => ("diff-modified", "M12 12h.01"),
    };
    let icon = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="18" x="3" y="3" rx="2"/><path d="{sign}"/></svg>"#
    );
    (name, icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_name_ends_early() {
        let width = |text: &str| text.chars().count() as f32;
        assert_eq!(fitting("name.rs", 7., width), "name.rs");
        assert_eq!(fitting("name.rs", 6.5, width), "name.…");
        assert_eq!(fitting("näme.rs", 3., width), "nä…");
        assert_eq!(fitting("name.rs", 1., width), "…");
        assert_eq!(fitting("name.rs", 0.5, width), "");
    }
}
