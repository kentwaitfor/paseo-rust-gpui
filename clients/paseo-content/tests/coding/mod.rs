//! Asks the languages about code, as an editor does.

use paseo_content::source::Text;
use paseo_content::source::buffer::{Edit, Selection};
use paseo_content::source::commands::{self, Broken, Indent};
use paseo_highlight::{Break, Language, Syntax};

pub fn syntax(text: &Text, language: Option<Language>) -> Syntax {
    Syntax::read_unless(text.whole(), language, || false).expect("nobody cancels it")
}

pub fn indent(syntax: &Syntax, place: usize, breaks: Break) -> Option<Indent> {
    match syntax.indent(place, breaks) {
        paseo_highlight::Indent::Same => None,
        paseo_highlight::Indent::After { code, steps } => Some(Indent { like: code, steps }),
    }
}

pub fn break_line(text: &Text, selection: Selection, syntax: &Syntax) -> Edit {
    let place = selection.range().start;
    let between = selection
        .is_empty()
        .then(|| syntax.between_brackets(place))
        .flatten();
    let breaks = if between.is_some() {
        Break::Two
    } else {
        Break::One
    };
    let indent = indent(syntax, place, breaks);
    commands::break_line(text, selection, Broken { indent, between })
}
