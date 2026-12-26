//! Keeps what somebody reads in its place while the lines around it move.

use std::sync::Arc;

use super::File;
use super::document::{Document, LineId};

/// What is at the top of the window, and how far below it. It is mostly above, so that is less than zero.
#[derive(Debug, Clone, PartialEq)]
pub enum Anchor {
    File {
        path: String,
        below: f64,
    },
    Line {
        path: String,
        id: LineId,
        /// Where the part of the line starts that is there.
        at: usize,
        below: f64,
    },
}

impl Anchor {
    pub(super) fn line_in(&self, path: &str) -> Option<LineId> {
        match self {
            Self::Line { path: of, id, .. } if of == path => Some(*id),
            _ => None,
        }
    }
}

/// What a page was like before it changed.
#[derive(Debug, Clone)]
pub struct Held {
    pub anchor: Option<Anchor>,
    scroll: f64,
    files: Vec<HeldFile>,
}

#[derive(Debug, Clone)]
struct HeldFile {
    file: Arc<File>,
    is_collapsed: bool,
    top: f64,
    bottom: f64,
}

impl Document {
    pub fn anchor(&self, scroll: f64) -> Option<Anchor> {
        let section = &self.sections()[self.section_at(scroll)?];
        let path = section.file.path.clone();
        let line_height = self.setting.line_height;
        let above = scroll - section.body();
        let rows = section.shown_rows();
        let first = rows.partition_point(|row| row.top + row.height <= above);
        let row = rows.get(first);
        let Some((row, cells)) = row.and_then(|row| Some((row, row.cells()?))) else {
            return Some(Anchor::File {
                path,
                below: section.top - scroll,
            });
        };
        let line = ((above - row.top).clamp(0., row.text_height()) / line_height).floor() as usize;
        let parts = cells.iter().map(|(_, cell)| {
            let (found, start) = cell.start_of(line, cell.text(&section.file));
            (cell.id, found, start)
        });
        // The side that goes on to there, if the other one is shorter.
        let parts: Vec<_> = parts.collect();
        let goes_on = parts.iter().find(|(_, found, _)| *found == line);
        let (id, line, at) = *goes_on.or(parts.first())?;
        Some(Anchor::Line {
            path,
            id,
            at,
            below: section.body() + row.top + line as f64 * line_height - scroll,
        })
    }

    /// How far the page has to be scrolled for an anchor to be where it was.
    pub fn scroll_to(&self, anchor: &Anchor) -> f64 {
        let (Anchor::File { path, below } | Anchor::Line { path, below, .. }) = anchor;
        let section = self
            .sections()
            .iter()
            .find(|section| section.file.path == *path);
        let Some(section) = section else {
            return 0.;
        };
        let line = match anchor {
            Anchor::File { .. } => None,
            Anchor::Line { id, at, .. } => section.shown_rows().iter().find_map(|row| {
                let (_, cell) = row.cells()?.iter().find(|(_, cell)| cell.id == *id)?;
                let line = cell.line_of(*at, cell.text(&section.file));
                Some(section.body() + row.top + line as f64 * self.setting.line_height)
            }),
        };
        (line.unwrap_or(section.top) - below).max(0.)
    }

    /// Remembers what is in sight before the page changes.
    pub fn hold(&self, scroll: f64) -> Held {
        let files = self.sections().iter().map(|section| HeldFile {
            file: section.file.clone(),
            is_collapsed: section.is_collapsed,
            top: section.top,
            bottom: section.bottom(),
        });
        Held {
            anchor: self.anchor(scroll),
            scroll,
            files: files.collect(),
        }
    }

    /// How far the page has to be scrolled now. If one file was opened or closed, its header stays where it was.
    pub fn scroll_after(&self, held: &Held) -> f64 {
        let mut toggled = held.files.iter().filter_map(|before| {
            let mut now = self.sections().iter();
            let now = now.find(|now| now.file.path == before.file.path)?;
            (now.is_collapsed != before.is_collapsed).then_some((before, now))
        });
        if let (Some((before, now)), None) = (toggled.next(), toggled.next()) {
            let is_at_top = before.top <= held.scroll && held.scroll < before.bottom;
            let below = if is_at_top {
                0.
            } else {
                before.top - held.scroll
            };
            return (now.top - below).max(0.);
        }
        held.anchor
            .as_ref()
            .map_or(held.scroll, |anchor| self.scroll_to(anchor))
    }
}
