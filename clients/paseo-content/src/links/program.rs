//! Asks before a link opens another program, and remembers which programs are always allowed.

use std::collections::{BTreeSet, VecDeque};
use std::fmt;

use serde_json::{Value, json};

use super::address::is_blocked;

/// What an address of another program starts with, such as `vscode:`. It is one that a person may
/// allow, so never that of a web page, of Paseo itself, or of something dangerous.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Scheme(String);

impl Scheme {
    /// `text` ends with the colon.
    pub fn of(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        let name = text.strip_suffix(':')?;
        let is_valid = name.starts_with(|c: char| c.is_ascii_lowercase())
            && name.bytes().all(|c| {
                c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'+' | b'.' | b'-')
            });
        // The app has links of its own, and those of Paseo lead to the same places.
        let is_own = matches!(name, "http" | "https" | "paseo" | "paseo-rs");
        (is_valid && !is_own && !is_blocked(name)).then_some(Self(text))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The programs that links may open without a question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Allowed(BTreeSet<Scheme>);

/// What was kept is not what this or Paseo wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unreadable;

impl Allowed {
    /// Leaves out what nobody can allow. Paseo's shape.
    pub fn read(text: &str) -> Result<Self, Unreadable> {
        let kept: Value = serde_json::from_str(text).map_err(|_| Unreadable)?;
        let kept = kept.as_object().ok_or(Unreadable)?;
        let is_known = |name: &String| matches!(&**name, "version" | "allowedProtocols");
        let version = kept.get("version").and_then(Value::as_f64);
        if version != Some(1.) || !kept.keys().all(is_known) {
            return Err(Unreadable);
        }
        let schemes = kept.get("allowedProtocols").and_then(Value::as_array);
        let schemes = schemes.ok_or(Unreadable)?.iter().map(Value::as_str);
        let schemes: Option<Vec<&str>> = schemes.collect();
        let schemes = schemes.ok_or(Unreadable)?;
        Ok(Self(schemes.into_iter().filter_map(Scheme::of).collect()))
    }

    pub fn write(&self) -> String {
        let schemes: Vec<&str> = self.schemes().map(Scheme::as_str).collect();
        format!(
            "{:#}\n",
            json!({ "version": 1, "allowedProtocols": schemes })
        )
    }

    pub fn schemes(&self) -> impl Iterator<Item = &Scheme> {
        self.0.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A link that waits for an answer. `W` is what the question belongs to, such as a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<W> {
    pub scheme: Scheme,
    pub url: String,
    pub from: W,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    No,
    Once,
    Always,
}

/// What has to be done now.
#[derive(Debug, PartialEq, Eq)]
#[must_use]
pub enum Step<W> {
    Open(String),
    Ask(Request<W>),
    /// Write [`Questions::allowed`] down.
    Keep,
}

/// All links to other programs come through here. There is one question at a time.
#[derive(Debug)]
pub struct Questions<W> {
    allowed: Allowed,
    /// The first one is being asked.
    waiting: VecDeque<Request<W>>,
    /// Nothing was allowed any longer after the first one was asked, so "always" counts only once.
    is_outdated: bool,
}

impl<W: Clone> Questions<W> {
    pub const fn new(allowed: Allowed) -> Self {
        Self {
            allowed,
            waiting: VecDeque::new(),
            is_outdated: false,
        }
    }

    pub const fn allowed(&self) -> &Allowed {
        &self.allowed
    }

    /// Somebody pressed the link. The same one does nothing while it waits.
    pub fn follow(&mut self, request: Request<W>) -> Option<Step<W>> {
        if self.allowed.0.contains(&request.scheme) {
            return Some(Step::Open(request.url));
        }
        if self.waiting.iter().any(|other| other.url == request.url) {
            return None;
        }
        self.waiting.push_back(request.clone());
        (self.waiting.len() == 1).then(|| self.ask(request))
    }

    fn ask(&mut self, request: Request<W>) -> Step<W> {
        self.is_outdated = false;
        Step::Ask(request)
    }

    /// Answers the link that is being asked about.
    pub fn answer(&mut self, answer: Answer) -> Vec<Step<W>> {
        let Some(Request { scheme, url, .. }) = self.waiting.pop_front() else {
            return vec![];
        };
        let mut steps = vec![];
        if answer == Answer::Always && !self.is_outdated && self.allowed.0.insert(scheme) {
            steps.push(Step::Keep);
        }
        if answer != Answer::No {
            steps.push(Step::Open(url));
        }
        // The answer may be one for those that come next, too.
        while let Some(next) = self.waiting.front() {
            if !self.allowed.0.contains(&next.scheme) {
                let next = next.clone();
                steps.push(self.ask(next));
                break;
            }
            steps.extend(self.waiting.pop_front().map(|next| Step::Open(next.url)));
        }
        steps
    }

    /// Asks about all of them again from now on. Write [`Self::allowed`] down then.
    pub fn reset(&mut self) {
        self.allowed = Allowed::default();
        self.is_outdated = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(scheme: &str, url: &str) -> Request<()> {
        Request {
            scheme: Scheme::of(scheme).unwrap(),
            url: url.into(),
            from: (),
        }
    }

    fn open(url: &str) -> Step<()> {
        Step::Open(url.into())
    }

    fn names(allowed: &Allowed) -> Vec<&str> {
        allowed.schemes().map(Scheme::as_str).collect()
    }

    #[test]
    fn only_some_schemes_can_be_allowed() {
        assert_eq!(Scheme::of(" VSCODE: ").unwrap().as_str(), "vscode:");
        assert!(Scheme::of("custom+app-1.0:").is_some());
        for invalid in [
            "http:",
            "https:",
            "paseo:",
            "paseo-rs:",
            "file:",
            "javascript:",
            "ms-msdt:",
            "intent:",
            "content:",
            "android-app:",
            "bad scheme",
            "vscode",
            "1a:",
            ":",
            "",
        ] {
            assert_eq!(Scheme::of(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn what_is_always_allowed_is_not_asked_again() {
        let mut questions = Questions::new(Allowed::default());
        let first = request("vscode:", "vscode://a");
        assert_eq!(questions.follow(first.clone()), Some(Step::Ask(first)));
        assert_eq!(questions.answer(Answer::Once), [open("vscode://a")]);
        assert!(questions.allowed().is_empty());

        let second = request("vscode:", "vscode://b");
        assert_eq!(questions.follow(second.clone()), Some(Step::Ask(second)));
        let steps = questions.answer(Answer::Always);
        assert_eq!(steps, [Step::Keep, open("vscode://b")]);
        let third = questions.follow(request("vscode:", "vscode://c"));
        assert_eq!(third, Some(open("vscode://c")));

        questions.reset();
        let fourth = request("vscode:", "vscode://d");
        assert_eq!(questions.follow(fourth.clone()), Some(Step::Ask(fourth)));
        assert_eq!(questions.answer(Answer::No), []);
        assert_eq!(questions.answer(Answer::Once), []);
    }

    #[test]
    fn questions_come_one_after_the_other() {
        let mut questions = Questions::new(Allowed::default());
        let other = request("cursor:", "cursor://c");
        assert!(questions.follow(request("vscode:", "vscode://a")).is_some());
        assert_eq!(questions.follow(request("vscode:", "vscode://a")), None);
        assert_eq!(questions.follow(request("vscode:", "vscode://b")), None);
        assert_eq!(questions.follow(other.clone()), None);
        let steps = [
            Step::Keep,
            open("vscode://a"),
            open("vscode://b"),
            Step::Ask(other),
        ];
        assert_eq!(questions.answer(Answer::Always), steps);
        // It was asked before the reset, which counts more.
        questions.reset();
        assert_eq!(questions.answer(Answer::Always), [open("cursor://c")]);
        assert!(questions.allowed().is_empty());
        // The next question is not older than the reset.
        assert!(questions.follow(request("cursor:", "cursor://d")).is_some());
        let steps = questions.answer(Answer::Always);
        assert_eq!(steps, [Step::Keep, open("cursor://d")]);
    }

    #[test]
    fn it_is_kept_in_paseos_shape() {
        let text = "{\n  \"version\": 1,\n  \"allowedProtocols\": [\n    \"cursor:\",\n    \"vscode:\"\n  ]\n}\n";
        let allowed = Allowed::read(text).unwrap();
        assert_eq!(names(&allowed), ["cursor:", "vscode:"]);
        assert_eq!(allowed.write(), text);
        let text = "{\n  \"version\": 1,\n  \"allowedProtocols\": []\n}\n";
        assert_eq!(Allowed::default().write(), text);
        // Somebody else wrote these.
        let text = r#"{"version":1,"allowedProtocols":[" VSCode:","file:","vscode:","http:"]}"#;
        assert_eq!(names(&Allowed::read(text).unwrap()), ["vscode:"]);
        for text in [
            "",
            "{",
            "[]",
            r#"{"version":2,"allowedProtocols":[]}"#,
            r#"{"version":1}"#,
            r#"{"version":1,"allowedProtocols":[1]}"#,
            r#"{"version":1,"allowedProtocols":[],"more":1}"#,
        ] {
            assert_eq!(Allowed::read(text), Err(Unreadable), "{text}");
        }
    }
}
