//! An element of a web page that the user chose for the agent.

use std::fmt::Write as _;
use std::sync::Arc;

/// What the page says about the element, and what the user says about it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Element {
    /// The page that it is on.
    pub url: String,
    pub selector: String,
    pub tag: String,
    pub text: String,
    /// The whole element. Paseo keeps up to [`Element::MOST_HTML`] of it, see [`cut`].
    pub html: String,
    /// Names and values, as the browser computed them.
    pub styles: Vec<(String, String)>,
    pub area: Area,
    pub made_by: Option<MadeBy>,
    /// The closest one comes first.
    pub parents: Vec<String>,
    pub children: Vec<String>,
    pub comment: Option<String>,
    /// How it looks, as a PNG file.
    pub picture: Option<Arc<[u8]>>,
}

/// Where the element is on the page, in whole pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The code that made the element, as far as React tells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MadeBy {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub component: Option<String>,
}

/// The styles that the agent hears of.
const TOLD: [&str; 5] = [
    "display",
    "position",
    "font-size",
    "color",
    "background-color",
];

impl Element {
    pub const MOST_HTML: usize = 2000;

    /// What the agent reads about it.
    pub fn for_agent(&self) -> String {
        let mut told = format!("<browser-element url=\"{}\">\n", self.url);
        let mut line = |name: &str, value: &str| {
            // Writing to a text does not fail.
            let _ = writeln!(told, "  {name}: {value}");
        };
        if let Some(source) = self.source() {
            line("source", &source);
        }
        line("selector", &self.selector);
        let text = cut(trim(&self.text), 200);
        if !text.is_empty() {
            line("text", &serde_json::Value::from(text).to_string());
        }
        let Area { width, height, .. } = self.area;
        line("size", &format!("{width}x{height}"));
        let styles = self.styles.iter();
        let styles = styles.filter(|(name, _)| TOLD.contains(&&**name));
        let styles: Vec<_> = styles.map(|(name, is)| format!("{name}: {is}")).collect();
        if !styles.is_empty() {
            line("styles", &styles.join("; "));
        }
        if !self.parents.is_empty() {
            let closest = &self.parents[..self.parents.len().min(3)];
            line("parents", &closest.join(" > "));
        }
        if let Some(comment) = self.said() {
            line("feedback", comment);
        }
        line("html", &cut(trim(&self.html), 800));
        told + "</browser-element>"
    }

    fn source(&self) -> Option<String> {
        let by = self.made_by.as_ref()?;
        let file = by.file.as_deref().filter(|file| !file.is_empty())?;
        let place = [by.line, by.column].into_iter().flatten();
        let place: String = place.map(|at| format!(":{at}")).collect();
        let component = by.component.as_ref().unwrap_or(&self.tag);
        Some(format!("{component} @ {file}{place}"))
    }

    /// The comment, if there is something in it.
    fn said(&self) -> Option<&str> {
        let comment = trim(self.comment.as_deref()?);
        (!comment.is_empty()).then_some(comment)
    }

    /// Two that are the same also have the same one.
    pub(crate) fn key(&self) -> String {
        let of = [&self.url, &self.selector, &self.tag, &self.text, &self.html];
        format!("browser_element:{of:?}{:?}", self.said())
    }
}

/// The start of a text that is longer than this, as JavaScript counts.
pub fn cut(text: &str, most: usize) -> String {
    let mut length = 0;
    let end = text.char_indices().find(|(_, letter)| {
        length += letter.len_utf16();
        length > most
    });
    match end {
        Some((end, _)) => format!("{}...", trim(&text[..end])),
        None => text.into(),
    }
}

/// Takes away what JavaScript does.
fn trim(text: &str) -> &str {
    text.trim_matches(|letter: char| {
        letter == '\u{feff}' || (letter.is_whitespace() && letter != '\u{85}')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_reads_what_it_is() {
        let style = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let mut element = Element {
            url: "http://localhost:3000/".into(),
            selector: "#save".into(),
            tag: "button".into(),
            text: " Save \"all\"\n".into(),
            html: "<button id=\"save\">Save</button>".into(),
            styles: vec![
                style("color", "red"),
                style("margin", "0px"),
                style("display", "flex"),
            ],
            area: Area {
                x: 1,
                y: 2,
                width: 80,
                height: 30,
            },
            made_by: Some(MadeBy {
                file: Some("src/save.tsx".into()),
                line: Some(12),
                ..MadeBy::default()
            }),
            parents: ["form", "main", "body", "html"].map(Into::into).into(),
            comment: Some(" Make it blue ".into()),
            ..Element::default()
        };
        let whole = r#"<browser-element url="http://localhost:3000/">
  source: button @ src/save.tsx:12
  selector: #save
  text: "Save \"all\""
  size: 80x30
  styles: color: red; display: flex
  parents: form > main > body
  feedback: Make it blue
  html: <button id="save">Save</button>
</browser-element>"#;
        assert_eq!(element.for_agent(), whole);
        element.comment = Some("  ".into());
        element.made_by = Some(MadeBy {
            component: Some("Save".into()),
            ..MadeBy::default()
        });
        element.text.clear();
        element.styles.clear();
        element.parents.clear();
        let least = r#"<browser-element url="http://localhost:3000/">
  selector: #save
  size: 80x30
  html: <button id="save">Save</button>
</browser-element>"#;
        assert_eq!(element.for_agent(), least);
    }

    #[test]
    fn a_long_text_is_cut_as_in_javascript() {
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(cut("ab cd", 3), "ab...");
        // This letter counts as two.
        assert_eq!(cut("a😀b", 3), "a😀...");
        assert_eq!(cut("a😀", 2), "a...");
    }
}
