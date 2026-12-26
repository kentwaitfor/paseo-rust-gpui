//! Updates of the programs behind the providers: which release is newer, and how an update goes.

use std::cmp::Ordering;
use std::collections::VecDeque;

use percent_encoding::percent_decode_str;
use url::Url;

/// How much of an updater's output is kept, in letters as JavaScript counts them. The oldest goes first.
const KEPT: usize = 64 * 1024;

/// What is known about a newer release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    Current,
    Available(String),
    /// The text says why nobody can tell.
    Unknown(String),
}

/// Such as `0.200.0-alpha.1`.
struct Release<'a> {
    text: &'a str,
    /// Numbers as JavaScript has them, so they never overflow.
    numbers: [f64; 3],
    /// It comes before the release with the same numbers.
    is_early: bool,
}

impl<'a> Release<'a> {
    /// The first release that a text names.
    fn find(text: &'a str) -> Option<Self> {
        let is_word = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
        let mut before = None;
        for (at, letter) in text.char_indices() {
            if letter.is_ascii_digit()
                && !before.is_some_and(is_word)
                && let Some(release) = Self::at_start(&text[at..])
            {
                return Some(release);
            }
            before = Some(letter);
        }
        None
    }

    fn at_start(text: &'a str) -> Option<Self> {
        let number = |text: &'a str| {
            let end = text.find(|letter: char| !letter.is_ascii_digit());
            let (number, rest) = text.split_at(end.unwrap_or(text.len()));
            Some((number.parse::<f64>().ok()?, rest))
        };
        let (major, rest) = number(text)?;
        let (minor, rest) = number(rest.strip_prefix('.')?)?;
        let (patch, rest) = number(rest.strip_prefix('.')?)?;
        let early = rest.strip_prefix('-').map_or("", |early| {
            let is_part = |letter: char| letter.is_ascii_alphanumeric() || ".-".contains(letter);
            let end = early.find(|letter| !is_part(letter));
            &early[..end.unwrap_or(early.len())]
        });
        let is_early = !early.is_empty();
        let length = text.len() - rest.len() + if is_early { early.len() + 1 } else { 0 };
        Some(Self {
            text: &text[..length],
            numbers: [major, minor, patch],
            is_early,
        })
    }

    /// `None` between two early versions of one release.
    fn compare(&self, other: &Self) -> Option<Ordering> {
        let order = self.numbers.partial_cmp(&other.numbers)?;
        if order.is_ne() {
            return Some(order);
        }
        match (self.is_early, other.is_early) {
            (true, true) => (self.text == other.text).then_some(Ordering::Equal),
            (is_early, other_is) => Some(other_is.cmp(&is_early)),
        }
    }
}

/// Whether the latest release is newer than the installed one.
pub fn compare(installed: Option<&str>, latest: &str) -> Check {
    let Some(installed) = installed.and_then(Release::find) else {
        return Check::Unknown("The installed version is not readable".into());
    };
    let Some(release) = Release::find(latest) else {
        return Check::Unknown(format!("Unrecognized release {latest}"));
    };
    match release.compare(&installed) {
        None => Check::Unknown(format!(
            "Cannot compare {} with {}",
            installed.text, release.text
        )),
        Some(Ordering::Greater) => Check::Available(latest.trim().into()),
        Some(_) => Check::Current,
    }
}

/// The program's name in Homebrew, if Homebrew installed the program at this path as a cask.
pub fn cask_of(program: &str) -> Option<&str> {
    let places = program.match_indices("/Caskroom/");
    let mut names = places.filter_map(|(at, folder)| {
        let (name, _) = program[at + folder.len()..].split_once('/')?;
        (!name.is_empty()).then_some(name)
    });
    names.next()
}

/// Where GitHub sends people who look for the latest release does not name one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NoTag {
    #[error("{0} did not redirect to a release tag")]
    Elsewhere(Url),
    #[error("{0} returned an invalid release tag")]
    Invalid(Url),
}

/// The tag of the release that the page `…/releases/latest` leads to.
pub fn tag_of(page: &Url, location: &str) -> Result<String, NoTag> {
    let elsewhere = || NoTag::Elsewhere(page.clone());
    let target = page.join(location).map_err(|_| elsewhere())?;
    let tags = page.join("tag/").map_err(|_| elsewhere())?;
    let tag = target.path().strip_prefix(tags.path());
    let tag = tag.filter(|_| target.origin() == tags.origin());
    let tag = percent_decode_str(tag.ok_or_else(elsewhere)?).decode_utf8();
    let tag = tag.ok().filter(|tag| !tag.is_empty() && !tag.contains('/'));
    tag.map(Into::into)
        .ok_or_else(|| NoTag::Invalid(page.clone()))
}

/// Who wrote a part of an update's output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    Stdout,
    Stderr,
    /// The daemon itself.
    Message,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub voice: Voice,
    pub text: String,
}

/// How an update ended, with a text for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Succeeded(String),
    Failed(String),
}

/// One run of an updater.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    pub id: String,
    pub started_at: String,
    /// When and how it ended. `None` while it runs.
    pub ended: Option<(String, Outcome)>,
}

/// An update with the end of its output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramUpdate {
    pub operation: Operation,
    pub output: VecDeque<Piece>,
    /// Whether some of the output is gone.
    pub is_cut: bool,
    /// The length of the output.
    length: usize,
}

impl ProgramUpdate {
    pub fn start(id: String, now: String) -> Self {
        Self {
            operation: Operation {
                id,
                started_at: now,
                ended: None,
            },
            output: VecDeque::new(),
            is_cut: false,
            length: 0,
        }
    }

    pub fn is_running(&self) -> bool {
        self.operation.ended.is_none()
    }

    pub fn has_failed(&self) -> bool {
        matches!(self.operation.ended, Some((_, Outcome::Failed(_))))
    }

    /// Keeps a part of the output, and returns what is left of it.
    pub fn add(&mut self, mut piece: Piece) -> Piece {
        if let Some(start) = start_of_end(&piece.text, KEPT) {
            piece.text.drain(..start);
            self.is_cut = true;
        }
        self.length += length(&piece.text);
        self.output.push_back(piece.clone());
        while self.length > KEPT
            && let Some(oldest) = self.output.pop_front()
        {
            self.length -= length(&oldest.text);
            self.is_cut = true;
        }
        piece
    }

    pub fn end(&mut self, outcome: Outcome, now: String) {
        self.operation.ended = Some((now, outcome));
    }
}

fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Where the last `most` letters begin. `None` if the text is not longer.
fn start_of_end(text: &str, most: usize) -> Option<usize> {
    let mut over = length(text).checked_sub(most).filter(|over| *over > 0)?;
    let mut letters = text.char_indices();
    let start = letters.find(|(_, letter)| {
        let is_kept = over == 0;
        over = over.saturating_sub(letter.len_utf16());
        is_kept
    });
    Some(start.map_or(text.len(), |(start, _)| start))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn available(version: &str) -> Check {
        Check::Available(version.into())
    }

    #[test]
    fn compares_releases() {
        let compare = |installed, latest| super::compare(Some(installed), latest);
        assert_eq!(compare("1.2.3", "1.2.4\n"), available("1.2.4"));
        assert_eq!(compare("1.2.3", "1.10.0"), available("1.10.0"));
        assert_eq!(compare("1.2.3 (Claude Code)", "1.2.3"), Check::Current);
        assert_eq!(compare("2.0.0", "1.99.99"), Check::Current);
        assert_eq!(compare("1.2.3-alpha.1", "1.2.3"), available("1.2.3"));
        assert_eq!(compare("1.2.3", "1.2.3-alpha.1"), Check::Current);
        assert_eq!(compare("1.2.3-alpha.1", "1.2.3-alpha.1"), Check::Current);
        assert_eq!(compare("1.2.3-", "1.2.3"), Check::Current);
        let huge = "1.99999999999999999999999.0";
        assert_eq!(compare("1.0.0", huge), available(huge));
    }

    #[test]
    fn says_why_releases_cannot_be_compared() {
        let unknown = |text: &str| Check::Unknown(text.into());
        let unreadable = unknown("The installed version is not readable");
        assert_eq!(compare(None, "1.2.3"), unreadable);
        assert_eq!(compare(Some("nightly"), "what"), unreadable);
        // As in Paseo, a letter before the number hides the version.
        assert_eq!(compare(Some("v1.2.3"), "1.2.3"), unreadable);
        assert_eq!(
            compare(Some("1.2.3"), "soon"),
            unknown("Unrecognized release soon")
        );
        assert_eq!(
            compare(Some("codex 1.2.3-alpha.2, new"), "1.2.3-beta.1"),
            unknown("Cannot compare 1.2.3-alpha.2 with 1.2.3-beta.1")
        );
    }

    #[test]
    fn finds_the_cask_of_a_program() {
        let cask = |path| cask_of(path);
        assert_eq!(cask("/opt/Caskroom/codex/0.1.0/codex"), Some("codex"));
        assert_eq!(cask("/Caskroom//Caskroom/a/b"), Some("a"));
        assert_eq!(cask("/opt/Caskroom/codex"), None);
        assert_eq!(cask("/usr/bin/codex"), None);
    }

    #[test]
    fn reads_the_tag_from_where_github_leads() {
        let page = Url::parse("https://git.example/a/b/releases/latest").unwrap();
        let tag = |location| tag_of(&page, location);
        let whole = "https://git.example/a/b/releases/tag/rust-v1.2.3";
        assert_eq!(tag(whole).unwrap(), "rust-v1.2.3");
        assert_eq!(tag("/a/b/releases/tag/v1%2B2").unwrap(), "v1+2");
        let elsewhere = Err(NoTag::Elsewhere(page.clone()));
        assert_eq!(tag("https://example.com/a/b/releases/tag/v1"), elsewhere);
        assert_eq!(tag("/a/b/releases"), elsewhere);
        assert_eq!(tag("/sign-in"), elsewhere);
        let invalid = Err(NoTag::Invalid(page.clone()));
        assert_eq!(tag("/a/b/releases/tag/"), invalid);
        assert_eq!(tag("/a/b/releases/tag/v1%2F2"), invalid);
    }

    fn piece(text: String) -> Piece {
        Piece {
            voice: Voice::Stdout,
            text,
        }
    }

    #[test]
    fn keeps_the_end_of_the_output() {
        let mut update = ProgramUpdate::start("one".into(), "now".into());
        update.add(piece("a".repeat(KEPT - 1)));
        update.add(piece("b".into()));
        assert!(!update.is_cut);
        update.add(piece("c".into()));
        assert!(update.is_cut);
        let kept: Vec<_> = update.output.iter().map(|one| &*one.text).collect();
        assert_eq!(kept, ["b", "c"]);
    }

    #[test]
    fn cuts_a_part_that_is_too_long() {
        let mut update = ProgramUpdate::start("one".into(), "now".into());
        let told = update.add(piece(format!("x{}y", "a".repeat(KEPT))));
        assert_eq!(told.text, format!("{}y", "a".repeat(KEPT - 1)));
        assert_eq!(update.output, [told]);
        assert!(update.is_cut);
        // A letter that counts twice is kept only as a whole.
        let told = update.add(piece(format!("🦀{}", "a".repeat(KEPT - 1))));
        assert_eq!(told.text, "a".repeat(KEPT - 1));
        assert_eq!(update.output, [told]);
    }

    #[test]
    fn knows_how_it_ended() {
        let mut update = ProgramUpdate::start("one".into(), "now".into());
        assert!(update.is_running() && !update.has_failed());
        update.end(Outcome::Failed("no".into()), "later".into());
        assert!(!update.is_running() && update.has_failed());
        update.end(Outcome::Succeeded("yes".into()), "later".into());
        assert!(!update.has_failed());
    }
}
