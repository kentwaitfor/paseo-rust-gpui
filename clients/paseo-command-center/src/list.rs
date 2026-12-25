use crate::{App, Archived, Look, Row, RowId, Section, SectionId, Title};

/// Which way the list goes from the field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Down,
    /// On a phone the field is below the list, and the best row is next to it.
    Up,
}

/// How high the lines are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub one_line: f32,
    pub two_lines: f32,
    pub three_lines: f32,
    /// With the gaps around it.
    pub title: f32,
    /// Between two sections, with the gaps around it.
    pub divider: f32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line<T: App> {
    Title {
        section: SectionId,
        title: Option<Title>,
        /// On top of the title.
        has_divider: bool,
    },
    Row(Row<T>),
}

/// All lines from the field on. In a list that goes up, a title comes after its rows.
#[derive(Debug, Clone, PartialEq)]
pub struct List<T: App> {
    lines: Vec<Line<T>>,
    /// Where each line begins, seen from the field, and where the last one ends.
    offsets: Vec<f32>,
}

impl Metrics {
    /// Text of 14 points has the heights that the original was drawn for.
    pub fn new(font_size: f32, is_compact: bool) -> Self {
        let scaled = |height: f32| (height * (font_size / 14.).max(1.)).round();
        let insets = if is_compact { 24. } else { 12. };
        Self {
            one_line: scaled(insets + 20.),
            two_lines: scaled(insets + 34.),
            three_lines: scaled(insets + 50.),
            title: 16. + scaled(16.),
            divider: 17.,
        }
    }

    fn row<T: App>(&self, row: &Row<T>) -> f32 {
        match row {
            Row::Workspace(hit) | Row::Archived(Archived::Workspace(hit)) => {
                if hit.through.is_some() {
                    self.three_lines
                } else {
                    self.two_lines
                }
            }
            Row::Archived(Archived::Agent(_)) => self.two_lines,
            Row::File(_) | Row::ShowAll(_) => self.one_line,
            Row::Entry(entry) => match &entry.look {
                Look::Action { subtitle, .. }
                    if subtitle.as_ref().is_some_and(|text| !text.is_empty()) =>
                {
                    self.two_lines
                }
                _ => self.one_line,
            },
        }
    }

    fn line<T: App>(&self, line: &Line<T>) -> f32 {
        match line {
            Line::Row(row) => self.row(row),
            Line::Title {
                title, has_divider, ..
            } => {
                let title = if title.is_some() { self.title } else { 0. };
                title + if *has_divider { self.divider } else { 0. }
            }
        }
    }
}

impl<T: App> Default for List<T> {
    fn default() -> Self {
        Self {
            lines: vec![],
            offsets: vec![0.],
        }
    }
}

impl<T: App> List<T> {
    pub fn new(sections: Vec<Section<T>>, metrics: &Metrics, direction: Direction) -> Self {
        let mut list = Self::default();
        let last = sections.len().saturating_sub(1);
        for (index, section) in sections.into_iter().enumerate() {
            let has_divider = match direction {
                Direction::Down => index > 0,
                Direction::Up => index < last,
            };
            let title = (has_divider || section.title.is_some()).then_some(Line::Title {
                section: section.id,
                title: section.title,
                has_divider,
            });
            let rows = section.rows.into_iter().map(Line::Row);
            let (before, after) = match direction {
                Direction::Down => (title, None),
                Direction::Up => (None, title),
            };
            for line in before.into_iter().chain(rows).chain(after) {
                list.offsets.push(list.height() + metrics.line(&line));
                list.lines.push(line);
            }
        }
        list
    }

    pub fn lines(&self) -> &[Line<T>] {
        &self.lines
    }

    pub fn offsets(&self) -> &[f32] {
        &self.offsets
    }

    /// Of all lines.
    pub fn height(&self) -> f32 {
        self.offsets.last().copied().unwrap_or_default()
    }

    /// All that one can choose.
    pub fn rows(&self) -> impl DoubleEndedIterator<Item = &Row<T>> {
        self.lines.iter().filter_map(|line| match line {
            Line::Row(row) => Some(row),
            Line::Title { .. } => None,
        })
    }

    /// Where the row begins and ends.
    pub(crate) fn place(&self, id: &RowId<T>) -> Option<(f32, f32)> {
        let is_it = |line: &Line<T>| matches!(line, Line::Row(row) if row.id() == *id);
        let index = self.lines.iter().rposition(is_it)?;
        Some((self.offsets[index], self.offsets[index + 1]))
    }
}
