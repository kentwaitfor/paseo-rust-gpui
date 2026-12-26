//! Leaves out the dates below a Gantt chart that would be on top of others, as Paseo does.

use crate::letters::{Font, Letters, Measured};

const TICK: &str = "<g class=\"tick\"";

/// The lines of the dates stay.
pub(crate) fn thin<L: Letters>(svg: &str, letters: &Measured<L>) -> String {
    let mut thinned = String::with_capacity(svg.len());
    let mut parts = svg.split(TICK);
    thinned.push_str(parts.next().unwrap_or_default());
    let mut taken = f64::NEG_INFINITY;
    let mut grid_ends = false;
    for part in parts {
        // A chart may have dates above it too.
        if std::mem::take(&mut grid_ends) {
            taken = f64::NEG_INFINITY;
        }
        grid_ends = part.contains("class=\"grid\"");
        thinned.push_str(TICK);
        match label(part) {
            Some(label) => {
                let half = letters.width(label.said, label.font) / 2.;
                if label.middle - half < taken {
                    thinned.push_str(&part[..label.start]);
                    thinned.push_str(&part[label.end..]);
                } else {
                    taken = label.middle + half;
                    thinned.push_str(part);
                }
            }
            None => thinned.push_str(part),
        }
    }
    thinned
}

struct Label<'a> {
    said: &'a str,
    font: Font<'a>,
    middle: f64,
    /// Where its element is.
    start: usize,
    end: usize,
}

fn label(tick: &str) -> Option<Label<'_>> {
    const END: &str = "</text>";
    let own = &tick[..tick.find("</g>")?];
    let place = between(own, "translate(", ")")?;
    let middle = place.split(',').next()?.trim().parse().ok()?;
    let start = own.find("<text")?;
    let end = start + own[start..].find(END)? + END.len();
    let text = &own[start..end];
    let said = &text[text.find('>')? + 1..text.len() - END.len()];
    let size = between(text, "font-size=\"", "\"")?;
    let font = Font {
        family: "sans-serif",
        size: size.trim_end_matches("px").parse().ok()?,
        weight: "normal",
    };
    Some(Label {
        said,
        font,
        middle,
        start,
        end,
    })
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = text.find(start)? + start.len();
    let length = text[from..].find(end)?;
    Some(&text[from..from + length])
}
