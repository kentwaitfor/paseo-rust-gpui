//! Codex's skills. A message names one with a slash, and Codex wants it named with a dollar sign and
//! with the skill beside the text.

use paseo_core::agents::{Block, Command};
use serde_json::{Value, json};

use super::prompts;

/// What can follow a skill's name without being a part of it.
const ENDS: &[char] = &['.', ',', '!', '?', ';', ':', ')', ']', '}'];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    name: String,
    description: String,
    path: String,
}

impl Skill {
    /// The skills in Codex's answer that the user did not turn off. The first one with a name
    /// counts.
    pub fn read(listed: &Value) -> Vec<Self> {
        let folders = listed["data"].as_array().into_iter().flatten();
        let all = folders.flat_map(|folder| folder["skills"].as_array().into_iter().flatten());
        let mut skills: Vec<Self> = vec![];
        for skill in all.filter(|skill| skill["enabled"] != false) {
            let (Some(name), Some(path)) = (skill["name"].as_str(), skill["path"].as_str()) else {
                continue;
            };
            if skills.iter().any(|known| known.name == name) {
                continue;
            }
            let description = skill["description"].as_str();
            let description = description.or(skill["shortDescription"].as_str());
            skills.push(Self {
                name: name.into(),
                description: description.unwrap_or("Skill").into(),
                path: path.into(),
            });
        }
        skills
    }

    pub fn command(self) -> Command {
        prompts::skill(self.name, self.description)
    }

    /// The skill as a part of a message.
    pub fn part(&self) -> Value {
        json!({ "type": "skill", "name": self.name, "path": self.path })
    }
}

/// Whether the user may have named a skill in the text.
pub fn may_name(text: &str) -> bool {
    words(text).any(|(_, word)| name(word).is_some())
}

/// Names the skills in the user's own words as Codex wants it, and tells which ones there are.
pub fn name_in<'a>(blocks: &mut [Block], skills: &'a [Skill]) -> Vec<&'a Skill> {
    let mut named = vec![];
    for block in blocks {
        if let Block::Typed(text) = block {
            *text = rewrite(text, skills, &mut named);
        }
    }
    named
}

pub fn rewrite<'a>(text: &str, skills: &'a [Skill], named: &mut Vec<&'a Skill>) -> String {
    let mut new = String::new();
    let mut done = 0;
    for (at, word) in words(text) {
        let skill = name(word).and_then(|name| skills.iter().find(|skill| skill.name == name));
        let Some(skill) = skill else { continue };
        if !named.iter().any(|known| known.name == skill.name) {
            named.push(skill);
        }
        new.push_str(&text[done..at]);
        new.push('$');
        done = at + 1;
    }
    new + &text[done..]
}

/// The words that begin with a slash, and where they are.
fn words(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let words = text.split(char::is_whitespace);
    let words = words.filter(|word| word.len() > 1 && word.starts_with('/'));
    words.map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
}

/// The name in such a word. `None` for a path or something in quotes.
fn name(word: &str) -> Option<&str> {
    let name = word.strip_prefix('/')?.trim_end_matches(ENDS);
    (!name.is_empty() && !name.contains(['/', '"', '\''])).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed() -> Value {
        let skill = |name: &str| json!({ "name": name, "path": format!("/top/{name}") });
        let mut off = skill("off");
        off["enabled"] = false.into();
        let mut docs = skill("docs");
        docs["shortDescription"] = "Writes".into();
        json!({ "data": [
            { "skills": [docs, off, { "name": "no path" }] },
            { "skills": [skill("docs"), skill("test")] },
            { "skills": null },
        ] })
    }

    #[test]
    fn a_skill_counts_once_and_only_if_it_is_on() {
        let skills = Skill::read(&listed()).into_iter().map(Skill::command);
        let skills: Vec<_> = skills
            .map(|skill| (skill.name, skill.description))
            .collect();
        let expected = [("docs", "Writes"), ("test", "Skill")];
        assert_eq!(
            skills,
            expected.map(|(name, about)| (name.into(), about.into()))
        );
    }

    #[test]
    fn only_whole_words_name_a_skill() {
        let skills = Skill::read(&listed());
        for (text, new, names) in [
            ("/docs", "$docs", &["docs"][..]),
            (
                "Use /test, then\n/docs. And /docs",
                "Use $test, then\n$docs. And $docs",
                &["test", "docs"],
            ),
            (
                "(/docs) a/docs /docs/api.md /docs.md /other '/docs'",
                "",
                &[],
            ),
            ("//docs /", "", &[]),
        ] {
            let mut blocks = [Block::Typed(text.into())];
            let named = name_in(&mut blocks, &skills);
            let named: Vec<_> = named.iter().map(|skill| &*skill.name).collect();
            assert_eq!(named, names, "{text}");
            let new = if new.is_empty() { text } else { new };
            assert_eq!(blocks, [Block::Typed(new.into())]);
        }
    }

    #[test]
    fn a_path_is_no_reason_to_ask_for_the_skills() {
        assert!(may_name("see /docs"));
        assert!(!may_name("see /docs/api.md and a / b"));
    }

    #[test]
    fn attached_text_names_no_skill() {
        let attached = json!({ "type": "text", "text": "/docs" });
        let mut blocks = [Block::Attached(attached)];
        assert!(name_in(&mut blocks, &Skill::read(&listed())).is_empty());
    }
}
