//! Text that runs on from line to line, with everything that stands in it.
//!
//! This is what CSS calls an inline formatting context. The lines end where they do in Chromium.

use std::ops::Range;
use std::sync::Arc;

use gpui::{Hsla, LineLayout};
use icu_segmenter::WordSegmenter;
use icu_segmenter::options::WordBreakInvariantOptions;
use paseo_content::markdown::copy::Spot;

use super::face::{Face, Fonts, Reach};
use paseo_content::breaks::{breaks, is_space};

/// Stands in the text for something that is not text.
const OBJECT: char = '\u{fffc}';

/// How a part of a text looks and what it does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Look {
    pub face: Face,
    pub color: Hsla,
    pub strike: Option<Hsla>,
    /// Which link of the document it belongs to.
    pub link: Option<usize>,
    /// Whether a word that is too long for a line may break at any letter.
    pub breaks_anywhere: bool,
}

/// A box around a part of the text, such as inline code has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Frame {
    pub color: Hsla,
    pub radius: f32,
    /// Between the text and the outer edge.
    pub beside: f32,
    pub above: f32,
}

/// Something that stands in a line as if it were a letter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Object {
    pub kind: ObjectKind,
    pub width: f32,
    pub height: f32,
    pub margin: Margin,
    pub stands: Stands,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stands {
    /// Its middle is where the middle of a small letter is.
    InTheMiddle,
    /// So much of it is above the line that the letters stand on.
    OnTheLine { above: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum ObjectKind {
    Checkbox {
        is_checked: bool,
    },
    /// Which figure of the document it is.
    Picture(usize),
    /// Which part of a formula of the document it is.
    Formula(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Margin {
    pub left: f32,
    pub right: f32,
    pub above: f32,
    pub below: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spaces {
    /// Several count as one, and none starts a line.
    Collapse,
    /// Colored code has its line breaks apart from what is before them.
    Keep { is_colored: bool },
}

/// Collects what a passage holds, in order.
pub(crate) struct Builder {
    spaces: Spaces,
    text: String,
    looks: Vec<(usize, Look)>,
    origins: Vec<(usize, Spot)>,
    frames: Vec<(Range<usize>, Frame)>,
    objects: Vec<(usize, Object)>,
}

impl Builder {
    pub fn new(spaces: Spaces) -> Self {
        Self {
            spaces,
            text: String::new(),
            looks: Vec::new(),
            origins: Vec::new(),
            frames: Vec::new(),
            objects: Vec::new(),
        }
    }

    pub fn text(&mut self, text: &str, look: Look, origin: Spot) {
        let mut from = 0;
        while from < text.len() {
            let rest = &text[from..];
            let (kept, skipped) = match self.spaces {
                Spaces::Keep { .. } => (rest.len(), 0),
                Spaces::Collapse => self.next_words(rest),
            };
            if kept > 0 {
                self.start(
                    look,
                    Spot {
                        at: origin.at + from,
                        ..origin
                    },
                );
                self.text.extend(rest[..kept].chars().map(|c| match c {
                    '\t' | '\n' if self.spaces == Spaces::Collapse => ' ',
                    _ => c,
                }));
            }
            from += kept + skipped;
        }
    }

    /// How much of a text to keep, up to the end of the first space, and how much to skip then.
    fn next_words(&self, text: &str) -> (usize, usize) {
        let bytes = text.as_bytes();
        let is_after_space = self.text.as_bytes().last().is_none_or(|c| is_space(*c));
        if is_after_space && is_space(bytes[0]) {
            let spaces = bytes.iter().take_while(|c| is_space(**c)).count();
            return (0, spaces);
        }
        let double = bytes
            .windows(2)
            .position(|two| is_space(two[0]) && is_space(two[1]));
        (double.map_or(bytes.len(), |at| at + 1), 0)
    }

    fn start(&mut self, look: Look, origin: Spot) {
        let at = self.text.len();
        if self.looks.last().is_none_or(|(_, last)| *last != look) {
            self.looks.push((at, look));
        }
        self.origins.push((at, origin));
    }

    pub fn end_line(&mut self, look: Look, origin: Spot) {
        self.start(look, origin);
        self.text.push('\n');
    }

    pub fn object(&mut self, object: Object, look: Look, origin: Spot) {
        self.start(look, origin);
        self.objects.push((self.text.len(), object));
        self.text.push(OBJECT);
    }

    /// Puts a frame around everything that `fill` adds.
    pub fn framed(&mut self, frame: Frame, fill: impl FnOnce(&mut Self)) {
        let start = self.text.len();
        fill(self);
        if self.text.len() > start {
            self.frames.push((start..self.text.len(), frame));
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn shape(self, fonts: &Fonts) -> Passage {
        Passage::new(self, fonts)
    }
}

/// A stretch of text in one font.
#[derive(Debug, Clone)]
pub(crate) struct Stretch {
    pub range: Range<usize>,
    pub face: Face,
    pub reach: Reach,
    pub glyphs: Arc<LineLayout>,
    /// Where it starts if the whole passage were one line.
    pub x: f32,
}

/// Where a letter starts if the whole passage were one line.
#[derive(Debug, Clone, Copy)]
struct Stop {
    at: usize,
    x: f32,
    /// How much of a frame comes between there and the letter.
    lead: f32,
}

/// The parts of the text that stay together.
#[derive(Debug, Clone, Copy)]
struct Word {
    start: usize,
    /// Without the spaces after it.
    end: usize,
    next: usize,
    ends_line: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Passage {
    pub text: String,
    pub looks: Vec<(usize, Look)>,
    pub frames: Vec<(Range<usize>, Frame)>,
    pub objects: Vec<(usize, Object)>,
    pub stretches: Vec<Stretch>,
    spaces: Spaces,
    origins: Vec<(usize, Spot)>,
    stops: Vec<Stop>,
    words: Vec<Word>,
}

/// A line of a passage. Places are relative to the corner of the passage.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub range: Range<usize>,
    /// Where the spaces at its end start. They need no room.
    pub text_end: usize,
    pub x: f32,
    pub width: f32,
    pub top: f32,
    pub baseline: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Side {
    #[default]
    Left,
    Center,
    Right,
}

/// How the lines of a passage are set.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Setting {
    /// The font that gives each line its least height.
    pub face: Face,
    /// The font's own if there is none.
    pub line_height: Option<f32>,
    pub side: Side,
}

impl Passage {
    fn new(builder: Builder, fonts: &Fonts) -> Self {
        let Builder {
            text,
            looks,
            origins,
            frames,
            objects,
            spaces,
        } = builder;
        let mut passage = Self {
            words: words(&text),
            text,
            looks,
            frames,
            objects,
            spaces,
            stretches: Vec::new(),
            origins,
            stops: Vec::new(),
        };
        passage.shape(fonts);
        passage
    }

    fn shape(&mut self, fonts: &Fonts) {
        // Fonts change at these places, and letters are not joined across them.
        let mut cuts: Vec<usize> = self.looks.iter().map(|(at, _)| *at).collect();
        cuts.extend(
            self.frames
                .iter()
                .flat_map(|(range, _)| [range.start, range.end]),
        );
        cuts.extend(
            self.objects
                .iter()
                .flat_map(|(at, _)| [*at, at + OBJECT.len_utf8()]),
        );
        cuts.extend(
            self.text
                .match_indices(['\n', '\t'])
                .flat_map(|(at, _)| [at, at + 1]),
        );
        cuts.push(self.text.len());
        cuts.sort_unstable();
        cuts.dedup();
        let (mut x, mut start) = (0., 0);
        let mut line_x = 0.;
        let mut cuts = cuts.into_iter().peekable();
        while let Some(end) = cuts.next() {
            if end == start {
                continue;
            }
            let lead = self.edges(|frame| frame.start == start);
            if let Some((_, object)) = self.objects.iter().find(|(at, _)| *at == start) {
                self.stops.push(Stop { at: start, x, lead });
                x += lead + object.margin.left + object.width + object.margin.right;
            } else if self.text.as_bytes()[start] == b'\n' {
                self.stops.push(Stop { at: start, x, lead });
                line_x = x;
            } else if self.text.as_bytes()[start] == b'\t' {
                self.stops.push(Stop { at: start, x, lead });
                let face = self.look(start).face;
                let glyphs = fonts.tab(x + lead - line_x, face);
                let width = f32::from(glyphs.width);
                self.stretches.push(Stretch {
                    range: start..end,
                    face,
                    reach: fonts.reach(face),
                    glyphs,
                    x: x + lead,
                });
                x += lead + width;
            } else {
                let face = self.look(start).face;
                let is_joined = |at: usize| {
                    at < self.text.len()
                        && self.look(at).face == face
                        && !matches!(self.text.as_bytes()[at], b'\n' | b'\t')
                        && !self.objects.iter().any(|(object, _)| *object == at)
                        && !self
                            .frames
                            .iter()
                            .any(|(range, _)| range.start == at || range.end == at)
                };
                let mut end = end;
                while is_joined(end) {
                    end = cuts.next().unwrap_or(self.text.len());
                }
                let glyphs = fonts.shape(&self.text[start..end], face);
                self.stops.push(Stop { at: start, x, lead });
                x += lead;
                self.stops.extend(letters(&glyphs).map(|(at, offset)| Stop {
                    at: start + at,
                    x: x + offset,
                    lead: 0.,
                }));
                let width = f32::from(glyphs.width);
                let reach = fonts.reach(face);
                self.stretches.push(Stretch {
                    range: start..end,
                    face,
                    reach,
                    glyphs,
                    x,
                });
                x += width;
                start = end;
                x += self.edges(|frame| frame.end == end);
                continue;
            }
            start = end;
            x += self.edges(|frame| frame.end == end);
        }
        self.stops.push(Stop {
            at: self.text.len(),
            x,
            lead: 0.,
        });
    }

    fn edges(&self, is_there: impl Fn(&Range<usize>) -> bool) -> f32 {
        let frames = self.frames.iter().filter(|(range, _)| is_there(range));
        frames.map(|(_, frame)| frame.beside).sum()
    }

    pub fn look(&self, at: usize) -> &Look {
        let after = self.looks.partition_point(|(start, _)| *start <= at);
        &self.looks[after.max(1) - 1].1
    }

    /// The looks in a part of the text, and where each of them is.
    pub fn looks_in(&self, range: Range<usize>) -> impl Iterator<Item = (Range<usize>, &Look)> {
        let first = self
            .looks
            .partition_point(|(start, _)| *start <= range.start)
            .max(1)
            - 1;
        self.looks[first..]
            .iter()
            .enumerate()
            .map_while(move |(at, (start, look))| {
                let end = self
                    .looks
                    .get(first + at + 1)
                    .map_or(self.text.len(), |(next, _)| *next);
                let part = range.start.max(*start)..range.end.min(end);
                (part.start < part.end).then_some((part, look))
            })
    }

    fn stop(&self, at: usize) -> Stop {
        let after = self.stops.partition_point(|stop| stop.at <= at);
        // The first of those at the same place, because a frame may start there.
        let mut index = after.max(1) - 1;
        while index > 0 && self.stops[index - 1].at == self.stops[index].at {
            index -= 1;
        }
        self.stops[index]
    }

    /// Where a line would start if it started here.
    pub fn x(&self, at: usize) -> f32 {
        self.stop(at).x
    }

    /// Where the letter itself starts.
    pub fn letter_x(&self, at: usize) -> f32 {
        let stop = self.stop(at);
        stop.x + stop.lead
    }

    fn width(&self, range: Range<usize>) -> f32 {
        self.x(range.end) - self.x(range.start)
    }

    fn breaks_anywhere(&self, at: usize) -> bool {
        self.look(at).breaks_anywhere
    }

    /// The places in a word where it may break if it is alone on its line and still too long. What a letter allows counts
    /// for the place after it.
    fn cuts(&self, word: Range<usize>) -> impl Iterator<Item = usize> {
        let first = self.stops.partition_point(|stop| stop.at <= word.start);
        self.stops[first..]
            .iter()
            .map(|stop| stop.at)
            .take_while(move |at| *at < word.end)
            .filter(|at| {
                let before = self.text[..*at].chars().next_back();
                let before = before.map_or(0, char::len_utf8);
                self.breaks_anywhere(at - before)
            })
    }

    /// The width it needs if it breaks wherever it can.
    pub fn least_width(&self) -> f32 {
        let widest = |word: &Word| {
            let mut start = word.start;
            let mut widest: f32 = 0.;
            for cut in self.cuts(word.start..word.end).chain([word.end]) {
                widest = widest.max(self.width(start..cut));
                start = cut;
            }
            widest
        };
        self.words.iter().map(widest).fold(0., f32::max)
    }

    /// The width it needs if it breaks only where it has to.
    pub fn full_width(&self) -> f32 {
        let (mut start, mut widest) = (0, 0_f32);
        for word in &self.words {
            widest = widest.max(self.width(start..word.end));
            if word.ends_line {
                start = word.next;
            }
        }
        widest
    }

    /// Sets the text in lines of at most `width`.
    pub fn lines(&self, width: f32, setting: Setting, fonts: &Fonts) -> Vec<Line> {
        let mut lines = Vec::new();
        let mut top = 0.;
        // Half a pixel of rounding must not send a word to the next line.
        let room = width + 0.01;
        for (range, text_end) in self.fill(room) {
            let used = self.width(range.start..text_end);
            let x = match setting.side {
                Side::Left => 0.,
                Side::Center => ((width - used) / 2.).max(0.),
                Side::Right => (width - used).max(0.),
            };
            let reach = self.reach(range.clone(), setting, fonts);
            lines.push(Line {
                x,
                width: used,
                top,
                baseline: top + reach.above,
                height: reach.above + reach.below,
                range,
                text_end,
            });
            top += reach.above + reach.below;
        }
        lines
    }

    /// Which part of the text is on which line, and where the spaces at its end start.
    fn fill(&self, room: f32) -> Vec<(Range<usize>, usize)> {
        let mut lines = Vec::new();
        let (mut start, mut end, mut text_end) = (0, 0, 0);
        for word in &self.words {
            if end > start && self.width(start..word.end) > room {
                lines.push((start..end, text_end));
                start = word.start;
            }
            if self.width(start..word.end) > room {
                let mut last = None;
                for cut in self.cuts(word.start..word.end).chain([word.end]) {
                    if let Some(last) = last.filter(|last| *last > start)
                        && self.width(start..cut) > room
                    {
                        lines.push((start..last, last));
                        start = last;
                    }
                    last = Some(cut);
                }
            }
            (end, text_end) = (word.next, word.end);
            if word.ends_line {
                lines.push((start..end, text_end));
                start = end;
            }
        }
        if end > start || lines.is_empty() {
            lines.push((start..end, text_end));
        }
        lines
    }

    fn reach(&self, range: Range<usize>, setting: Setting, fonts: &Fonts) -> Reach {
        let in_line = |reach: Reach| match setting.line_height {
            Some(height) => reach.in_line(height, fonts.scale),
            None => reach,
        };
        let mut reach = in_line(fonts.reach(setting.face));
        for stretch in self.stretches_in(range.clone()) {
            reach = reach.max(in_line(stretch.reach));
            // Letters that the font doesn't have come from others, which may be higher.
            if setting.line_height.is_none() {
                for run in &stretch.glyphs.runs {
                    reach = reach.max(fonts.reach_of(run.font_id, stretch.face.size));
                }
            }
        }
        let objects = self.objects.iter().filter(|(at, _)| range.contains(at));
        for (_, object) in objects {
            let above = object.above(setting.face, fonts);
            reach = reach.max(Reach {
                above: above + object.margin.above,
                below: object.height - above + object.margin.below,
            });
        }
        reach
    }

    pub fn stretches_in(&self, range: Range<usize>) -> impl Iterator<Item = &Stretch> {
        let first = self
            .stretches
            .partition_point(|stretch| stretch.range.end <= range.start);
        self.stretches[first..]
            .iter()
            .take_while(move |stretch| stretch.range.start < range.end)
    }

    /// What the letter at this place was made of.
    pub fn origin(&self, at: usize) -> Spot {
        let after = self.origins.partition_point(|(start, _)| *start <= at);
        let Some((start, origin)) = self.origins.get(after.max(1) - 1) else {
            return Spot::default();
        };
        Spot {
            at: origin.at + at - start,
            ..*origin
        }
    }

    /// The end of what the text was made of.
    pub fn end(&self) -> Spot {
        self.origin(self.text.len())
    }

    /// The letter on a line that is closest to a place, and whether its end is closer than its start.
    pub fn letter_at(&self, line: &Line, x: f32) -> (usize, bool) {
        let x = x - line.x + self.x(line.range.start);
        let first = self
            .stops
            .partition_point(|stop| stop.at < line.range.start);
        let end = line.text_end.max(line.range.start + 1);
        let stops = self.stops[first..].iter().take_while(|stop| stop.at < end);
        let Some(stop) = stops.take_while(|stop| stop.x <= x).last() else {
            return (line.range.start, false);
        };
        let after = self.stops.iter().skip(first).find(|next| next.at > stop.at);
        let end = after.map_or(stop.x, |next| next.x);
        (stop.at, x > (stop.x + stop.lead + end) / 2.)
    }

    /// The place before or after a letter.
    pub fn spot(&self, letter: usize, is_after: bool) -> Spot {
        let length = self.text[letter..].chars().next().map_or(0, char::len_utf8);
        let is_object = self.objects.iter().any(|(at, _)| *at == letter);
        let length = if is_object { 1 } else { length };
        let origin = self.origin(letter);
        Spot {
            at: origin.at + if is_after { length } else { 0 },
            ..origin
        }
    }

    /// Which parts of a line to mark when a part of the text is selected, from where to where. `goes_on` tells
    /// whether what follows the text is selected too. Then also the end of the last line is marked.
    pub fn marked(
        &self,
        line: &Line,
        selected: &Range<usize>,
        goes_on: bool,
        space: f32,
    ) -> Vec<(f32, f32)> {
        let is_hard = self.text[line.range.clone()].ends_with('\n');
        let end = match self.spaces {
            Spaces::Collapse => line.text_end,
            Spaces::Keep { .. } => line.range.end - usize::from(is_hard),
        };
        let part = line.range.start.max(selected.start)..end.min(selected.end);
        let offset = line.x - self.x(line.range.start);
        let mut marked = Vec::new();
        if part.start < part.end {
            for stretch in self.stretches_in(part.clone()) {
                let start = self.letter_x(part.start.max(stretch.range.start));
                let end = if part.end >= stretch.range.end {
                    stretch.x + f32::from(stretch.glyphs.width)
                } else {
                    self.letter_x(part.end)
                };
                marked.push((offset + start, offset + end));
            }
        }
        let is_last = line.range.end == self.text.len() && !is_hard;
        let reaches_over = if is_last {
            goes_on && selected.end >= self.text.len()
        } else {
            selected.end >= line.range.end && selected.start < line.range.end
        };
        let is_shown = match self.spaces {
            Spaces::Collapse => true,
            Spaces::Keep { is_colored } if is_hard => !is_colored,
            // The space that the line ends with has been marked as a letter.
            Spaces::Keep { .. } => is_last,
        };
        if reaches_over && is_shown {
            let end = offset + self.x(end);
            marked.push((end, end + space));
        }
        marked
    }

    /// The word around a letter, or the line of code or paragraph.
    pub fn word(&self, letter: usize) -> Range<usize> {
        let mut start = 0;
        let options = WordBreakInvariantOptions::default();
        for end in WordSegmenter::new_for_non_complex_scripts(options)
            .segment_str(&self.text)
            .skip(1)
        {
            if letter < end {
                return start..end;
            }
            start = end;
        }
        start..self.text.len()
    }

    pub fn whole_line(&self, letter: usize) -> Range<usize> {
        let start = self.text[..letter].rfind('\n').map_or(0, |at| at + 1);
        let end = self.text[letter..]
            .find('\n')
            .map_or(self.text.len(), |at| letter + at);
        match self.spaces {
            Spaces::Collapse => 0..self.text.len(),
            Spaces::Keep { .. } => start..end,
        }
    }

    /// The first place in the text that comes from there or from later.
    pub fn place_of(&self, origin: Spot) -> usize {
        let after = self.origins.partition_point(|(_, start)| *start <= origin);
        let Some(index) = after.checked_sub(1) else {
            return 0;
        };
        let (start, from) = self.origins[index];
        let end = self
            .origins
            .get(after)
            .map_or(self.text.len(), |(next, _)| *next);
        if from.leaf == origin.leaf {
            (start + origin.at - from.at).min(end)
        } else {
            end
        }
    }
}

impl Object {
    /// How much of it is above the line that the letters stand on.
    pub fn above(&self, face: Face, fonts: &Fonts) -> f32 {
        if let Stands::OnTheLine { above } = self.stands {
            return above;
        }
        let outer = self.margin.above + self.height + self.margin.below;
        (fonts.x_height(face) + outer) / 2. - self.margin.above
    }
}

/// The start of each letter in the text, and how far it is from the start in reading order.
fn letters(glyphs: &LineLayout) -> impl Iterator<Item = (usize, f32)> {
    let all = glyphs.runs.iter().flat_map(|run| run.glyphs.iter());
    let starts = all.clone().map(|glyph| f32::from(glyph.position.x));
    let ends = starts.skip(1).chain([f32::from(glyphs.width)]);
    let mut widths: Vec<(usize, f32)> = all
        .zip(ends)
        .map(|(glyph, end)| (glyph.index, end - f32::from(glyph.position.x)))
        .collect();
    // Hebrew and Arabic run the other way.
    widths.sort_by_key(|(index, _)| *index);
    widths.dedup_by(|next, first| {
        let is_same = next.0 == first.0;
        if is_same {
            first.1 += next.1;
        }
        is_same
    });
    widths.into_iter().scan(0., |x, (index, width)| {
        let start = *x;
        *x += width;
        Some((index, start))
    })
}

fn words(text: &str) -> Vec<Word> {
    let bytes = text.as_bytes();
    let mut starts = breaks(text);
    starts.push(text.len());
    let mut words = Vec::with_capacity(starts.len());
    let mut start = 0;
    let mut add = |start: usize, next: usize, ends_line: bool| {
        let spaces = bytes[start..next]
            .iter()
            .rev()
            .take_while(|c| is_space(**c))
            .count();
        words.push(Word {
            start,
            end: next - spaces,
            next,
            ends_line,
        });
    };
    for next in starts {
        while let Some(end) = bytes[start..next].iter().position(|c| *c == b'\n') {
            add(start, start + end + 1, true);
            start += end + 1;
        }
        if next > start {
            add(start, next, false);
            start = next;
        }
    }
    words
}
