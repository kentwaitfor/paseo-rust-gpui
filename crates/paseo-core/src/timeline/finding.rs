//! Finds words in the messages of a conversation.
//!
//! A client marks what it finds in the text that it shows, so Markdown is searched as it reads and
//! not as it is written. The counts are an estimate that the client corrects.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// What somebody looks for. Capital and small letters are the same, and any space fits between
/// two words.
pub struct Finder(Vec<Vec<char>>);

impl Finder {
    /// `None` if nothing was typed.
    pub fn new(typed: &str) -> Option<Self> {
        let words: Vec<_> = typed.split_whitespace().map(letters).collect();
        (!words.is_empty()).then_some(Self(words))
    }

    /// How often it is in a text.
    pub fn count(&self, text: &str) -> usize {
        let text = letters(text);
        let (mut count, mut at) = (0, 0);
        while at < text.len() {
            match self.ends(&text, at) {
                Some(end) => {
                    count += 1;
                    at = end;
                }
                None => at += 1,
            }
        }
        count
    }

    /// How often it is in what a reader sees of a Markdown text. A match never goes from one
    /// paragraph to the next.
    pub fn count_shown(&self, markdown: &str) -> usize {
        blocks(markdown).iter().map(|block| self.count(block)).sum()
    }

    /// Where a match that begins at `at` ends.
    fn ends(&self, text: &[char], mut at: usize) -> Option<usize> {
        for (index, word) in self.0.iter().enumerate() {
            if index > 0 {
                let spaces = text[at..].iter().take_while(|one| one.is_whitespace());
                at += Some(spaces.count()).filter(|&count| count > 0)?;
            }
            text[at..].starts_with(word).then_some(())?;
            at += word.len();
        }
        Some(at)
    }
}

/// Small letters, one for each letter of the text.
fn letters(text: &str) -> Vec<char> {
    let small = |letter: char| {
        let mut small = letter.to_lowercase();
        match (small.next(), small.next()) {
            (Some(one), None) => one,
            _ => letter,
        }
    };
    text.chars().map(small).collect()
}

/// The text of each paragraph, title, cell and piece of code.
fn blocks(markdown: &str) -> Vec<String> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut blocks = vec![String::new()];
    let mut in_images = 0;
    for event in Parser::new_ext(markdown, options) {
        let text = match event {
            // Shown as they are written.
            Event::Html(text) | Event::InlineHtml(text) => text,
            Event::Text(text) | Event::Code(text) => text,
            Event::SoftBreak | Event::HardBreak => "\n".into(),
            Event::Start(Tag::Image { .. }) => {
                in_images += 1;
                continue;
            }
            Event::End(TagEnd::Image) => {
                in_images -= 1;
                continue;
            }
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. })
            | Event::End(
                TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link,
            ) => continue,
            _ => {
                blocks.push(String::new());
                continue;
            }
        };
        // The text of an image is not on the screen.
        if in_images == 0
            && let Some(block) = blocks.last_mut()
        {
            block.push_str(&text);
        }
    }
    blocks.retain(|block| !block.is_empty());
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn check(typed: &str, markdown: &str, count: usize) {
        let finder = Finder::new(typed).unwrap();
        assert_eq!(finder.count_shown(markdown), count, "{typed}");
    }

    #[test]
    fn markdown_is_searched_as_it_reads() {
        let text = "İ😀hello **world** and hello *world*";
        check("Hello  world", text, 2);
        assert_eq!(Finder::new("hello world").unwrap().count(text), 0);
        check("hello & world", "hello &amp; **world**\nnext line", 1);
        check("world next", "hello &amp; **world**\nnext line", 1);
        check("a.b", "```ts\nconst value = 'a.b';\n```", 1);
        check("a.b", "axb", 0);
        check("name", "![name](a.png) [name](name) `name` <b>name</b>", 3);
        check(
            "cell",
            "| cell | cell |\n| --- | --- |\n| ~~cell~~ | x |",
            3,
        );
    }

    #[test]
    fn a_match_stays_in_its_paragraph() {
        let text = "target one\n\ntarget two\n\n- target three\n- end target";
        check("target", text, 4);
        check("end target", text, 1);
        check("two target", text, 0);
        check("one target", text, 0);
        check("aa", "aaaaa", 2);
        assert!(Finder::new(" \n").is_none());
    }
}
