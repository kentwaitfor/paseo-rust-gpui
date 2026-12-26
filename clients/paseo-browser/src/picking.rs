//! Choosing an element of a page, and the numbers at those that were chosen.
//!
//! The page does both itself, with scripts from Paseo. What they answer comes from the page, so it can be anything.

use paseo_browser_link::{Area, Point, View};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::address::Address;

/// What the person wants an element for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// The agent gets it, with a comment.
    Comment,
    /// It goes to the clipboard.
    Copy,
}

/// The element that the person chose.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    /// Of the page.
    pub url: String,
    pub selector: String,
    pub tag: String,
    pub text: String,
    #[serde(rename = "outerHTML")]
    pub html: String,
    #[serde(rename = "computedStyles")]
    pub styles: Vec<(String, String)>,
    /// In the view, in whole pixels.
    #[serde(rename = "boundingRect")]
    pub area: Area,
    /// How far the page was scrolled.
    scrolled: Point,
    #[serde(rename = "reactSource")]
    pub made_by: Option<MadeBy>,
    /// The closest one comes first.
    #[serde(rename = "parentChain")]
    pub parents: Vec<String>,
    pub children: Vec<String>,
}

/// The code that made it, as far as React tells.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MadeBy {
    pub file_name: Option<String>,
    pub line_number: Option<u32>,
    pub column_number: Option<u32>,
    pub component_name: Option<String>,
}

/// How it went.
#[derive(Clone, Debug, PartialEq)]
pub enum Chosen {
    Element(Box<Selection>),
    /// The person pressed Escape, or the page went away.
    Nothing,
    /// The page has not come far enough.
    Loading,
    Failed,
}

/// Lets the person choose. It answers only then, for [`Chosen::told`].
pub const PICK: &str = include_str!("scripts/pick.js");

/// Ends that without an element.
pub const CANCEL: &str = "if (window.__paseoSelector) window.__paseoSelector.destroy();";

/// Takes away what [`Marks::script`] drew.
pub const UNMARK: &str =
    "if (window.__paseoAnnotationMarkers) window.__paseoAnnotationMarkers.destroy();";

#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
enum Answer {
    Chosen { element: Box<Selection> },
    Cancelled,
    Loading,
    Failed,
}

impl Chosen {
    /// What [`PICK`] answered.
    pub fn told(answer: Result<Value, String>) -> Self {
        // It has no words of its own when it fails. This is only the page that goes away.
        let Ok(answer) = answer else {
            return Self::Nothing;
        };
        match serde_json::from_value(answer) {
            Ok(Answer::Chosen { element }) => Self::Element(element),
            Ok(Answer::Cancelled) => Self::Nothing,
            Ok(Answer::Loading) => Self::Loading,
            Ok(Answer::Failed) | Err(_) => Self::Failed,
        }
    }
}

impl Selection {
    /// What a picture of it shows, counted from the start of the page. `None` if nothing of it is in the view.
    pub(crate) fn in_view(&self, view: View) -> Option<Area> {
        let area = self.area;
        // As in Paseo, one that begins before the view keeps its size.
        let (x, y) = (area.x.max(0.), area.y.max(0.));
        let width = area.width.min(view.width as f32 - x);
        let height = area.height.min(view.height as f32 - y);
        (width > 0. && height > 0.).then_some(Area {
            x: x + self.scrolled.x,
            y: y + self.scrolled.y,
            width,
            height,
        })
    }

    /// Its text in one line, up to 60 letters.
    pub fn label(&self) -> String {
        let words: Vec<_> = self.text.split_whitespace().collect();
        let text = words.join(" ");
        if text.is_empty() {
            return self.tag.clone();
        }
        let mut length = 0;
        let end = text.char_indices().find(|(_, letter)| {
            // As JavaScript counts.
            length += letter.len_utf16();
            length > 60
        });
        let text = match end {
            Some((end, _)) => format!("{}...", text[..end].trim_end()),
            None => text,
        };
        format!("{} · {text}", self.tag)
    }
}

/// A number at an element that waits for the agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Counted over all pages.
    pub number: usize,
    /// The page that the element is on.
    pub url: String,
    pub selector: String,
}

/// All of a workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks(pub Vec<Mark>);

impl Marks {
    /// Draws those of the page at this address, if there are some.
    pub fn script(&self, on: &Address) -> Option<String> {
        let marks = self.0.iter();
        let marks = marks.filter(|mark| Address::meant_by(&mark.url) == *on);
        let marks: Vec<_> = marks
            .map(|mark| json!({ "index": mark.number, "selector": mark.selector }))
            .collect();
        if marks.is_empty() {
            return None;
        }
        let mark = include_str!("scripts/mark.js").trim_end();
        Some(format!("{mark}({})", Value::from(marks)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told() -> Value {
        json!({ "state": "chosen", "element": {
            "url": "http://localhost:3000/", "selector": "#save", "tag": "button", "text": " Save\n all ",
            "outerHTML": "<button>", "computedStyles": [["width", "80px"], ["color", "red"]],
            "boundingRect": { "x": -0.0, "y": 20, "width": 80, "height": 30 },
            "scrolled": { "x": 0, "y": 1000.5 },
            "reactSource": { "fileName": "a.tsx", "lineNumber": 3, "columnNumber": null, "componentName": null },
            "parentChain": ["form", "body"], "children": [],
        } })
    }

    fn chosen() -> Selection {
        match Chosen::told(Ok(told())) {
            Chosen::Element(selection) => *selection,
            other => panic!("{other:?}"),
        }
    }

    const VIEW: View = View {
        width: 400,
        height: 300,
        scale: 2.,
    };

    #[test]
    fn a_page_can_say_anything() {
        assert_eq!(chosen().styles[0].0, "width", "the order stays");
        let state = |state: &str| Chosen::told(Ok(json!({ "state": state })));
        assert_eq!(state("cancelled"), Chosen::Nothing);
        assert_eq!(state("loading"), Chosen::Loading);
        assert_eq!(state("failed"), Chosen::Failed);
        // It says so, but gives nothing.
        assert_eq!(state("chosen"), Chosen::Failed);
        assert_eq!(Chosen::told(Ok(Value::Null)), Chosen::Failed);
        assert_eq!(Chosen::told(Err("It left.".into())), Chosen::Nothing);
    }

    #[test]
    fn only_what_is_in_view_becomes_a_picture() {
        let mut one = chosen();
        let area = |x, y, width, height| Area {
            x,
            y,
            width,
            height,
        };
        assert_eq!(one.in_view(VIEW), Some(area(0., 1020.5, 80., 30.)));
        one.area = area(-10., 290., 500., 30.);
        assert_eq!(one.in_view(VIEW), Some(area(0., 1290.5, 400., 10.)));
        one.area = area(0., 300., 80., 30.);
        assert_eq!(one.in_view(VIEW), None);
        one.area = area(0., 0., 0., 30.);
        assert_eq!(one.in_view(VIEW), None);
    }

    #[test]
    fn a_label_is_one_short_line() {
        let mut one = chosen();
        assert_eq!(one.label(), "button · Save all");
        one.text = " \n".into();
        assert_eq!(one.label(), "button");
        one.text = "a".repeat(61);
        assert_eq!(one.label(), format!("button · {}...", "a".repeat(60)));
    }

    #[test]
    fn a_page_gets_the_numbers_of_its_own_elements() {
        let mark = |number, url: &str| Mark {
            number,
            url: url.into(),
            selector: format!("#e{number}"),
        };
        let marks = Marks(vec![
            mark(1, "http://localhost:3000/"),
            mark(2, "http://b/"),
        ]);
        let on = |address: &str| marks.script(&Address::meant_by(address));
        assert!(
            on("http://b/")
                .unwrap()
                .ends_with(r##")([{"index":2,"selector":"#e2"}])"##)
        );
        assert_eq!(on("http://c/"), None);
    }
}
