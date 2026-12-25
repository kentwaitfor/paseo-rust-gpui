//! Looks for what was asked for after `/`, and for the word at the caret.

use std::ops::Range;
use std::rc::Rc;

use crate::keymap::{Motion, MotionArgs, Query};
use crate::motions::WordKind;
use crate::pattern::{Found, Pattern, Search, Unreadable, escaped, from_vim, separators};
use crate::places::Pos;
use crate::session::Session;
use crate::state::{Fault, Outcome};
use crate::units::FAR;

/// So much is looked through at once when going back.
const CHUNK: usize = 10000;

/// Goes from match to match.
#[derive(Debug, Clone)]
pub struct Finder {
    search: Search,
    first: usize,
    pub last: Option<Found>,
    after_empty: bool,
}

impl Finder {
    pub fn new(pattern: &Pattern, first: usize) -> Outcome<Self> {
        Ok(Self {
            search: pattern.search().map_err(|Unreadable(error)| Fault(error))?,
            first,
            last: None,
            after_empty: false,
        })
    }

    pub fn find(&mut self, text: &str, back: bool) -> Option<Range<usize>> {
        let found = if back {
            match &self.last {
                Some(last) if self.after_empty => last.range.end.checked_sub(1),
                Some(last) => Some(last.range.start),
                None => Some(self.first),
            }
            .and_then(|to| self.find_before(text, text.floor_char_boundary(to)))
        } else {
            let from = match &self.last {
                Some(last) if self.after_empty => {
                    let next = text[last.range.end..].chars().next();
                    last.range.end + next.map_or(1, char::len_utf8)
                }
                Some(last) => last.range.end,
                None => self.first,
            };
            (from <= text.len())
                .then(|| self.search.over(text, from..text.len()).next())
                .flatten()
        };
        self.after_empty = found.as_ref().is_some_and(|found| found.range.is_empty());
        self.last = found;
        self.last.as_ref().map(|found| found.range.clone())
    }

    fn find_before(&self, text: &str, to: usize) -> Option<Found> {
        for size in 1.. {
            let start = text.floor_char_boundary(to.saturating_sub(size * CHUNK));
            let last = self.search.over(text, start..to).last();
            if start == 0 {
                return last;
            }
            if let Some(last) = last.filter(|last| last.range.start > start + 10) {
                return Some(last);
            }
        }
        None
    }

    /// What was found is something else now.
    pub fn replaced(&mut self, len: usize) {
        if let Some(last) = &mut self.last {
            last.range.end = last.range.start + len;
        }
    }
}

impl Session<'_> {
    fn finder(&self, pattern: &Pattern, from: Pos) -> Outcome<Finder> {
        Finder::new(pattern, self.index(from))
    }

    fn places(&self, range: &Range<usize>) -> (Pos, Pos) {
        (self.pos(range.start), self.pos(range.end))
    }

    /// Starts again at the other end of the text.
    fn finder_around(&self, pattern: &Pattern, back: bool) -> Outcome<Finder> {
        let from = if back {
            Pos::new(self.last_line(), FAR)
        } else {
            Pos::new(0, 0)
        };
        self.finder(pattern, from)
    }

    pub fn find_next(&self, back: bool, pattern: &Pattern, repeat: i64) -> Outcome<Option<Pos>> {
        let text = self.editor.text();
        let from = self.head();
        let mut finder = self.finder(pattern, from)?;
        for round in 0..repeat {
            let mut found = finder.find(text, back);
            if round == 0
                && let Some(here) = found.clone().filter(|range| self.pos(range.start) == from)
            {
                let last = if back { here.start } else { here.end };
                found = finder.find(text, back);
                let is_empty_here = found.as_ref().is_some_and(|range| *range == (last..last));
                let ends_line = text[last..].is_empty() || text[last..].starts_with('\n');
                if is_empty_here && ends_line {
                    found = finder.find(text, back);
                }
            }
            if found.is_none() {
                finder = self.finder_around(pattern, back)?;
                if finder.find(text, back).is_none() {
                    return Ok(None);
                }
            }
        }
        Ok(finder.last.map(|found| self.pos(found.range.start)))
    }

    /// The match that the caret is in, or else the next one.
    pub fn find_next_or_here(
        &self,
        back: bool,
        pattern: &Pattern,
        repeat: i64,
    ) -> Outcome<Option<(Pos, Pos)>> {
        let text = self.editor.text();
        let from = self.head();
        let mut finder = self.finder(pattern, from)?;
        let found = finder.find(text, !back);
        let is_here = found.is_some_and(|range| self.pos(range.start) == from);
        if is_here && !self.vim.state.is_visual {
            finder.find(text, !back);
        }
        for _ in 0..repeat {
            if finder.find(text, back).is_none() {
                finder = self.finder_around(pattern, back)?;
                if finder.find(text, back).is_none() {
                    return Ok(None);
                }
            }
        }
        Ok(finder.last.map(|found| self.places(&found.range)))
    }

    /// Reads an expression with what is after its `/`.
    pub fn read_query(
        &mut self,
        typed: &str,
        ignores_case: bool,
        smart_case: bool,
    ) -> Result<Option<Pattern>, Unreadable> {
        self.shared
            .registers
            .get(Some('/'))
            .set(typed, false, false);
        let slash = separators(typed, '/').first().copied();
        let (source, flags) = typed.split_at(slash.unwrap_or(typed.len()));
        if source.is_empty() {
            return Ok(None);
        }
        let source = if self.shared.reads_javascript() {
            source.to_owned()
        } else {
            from_vim(source)
        };
        let ignores_case = if smart_case {
            !source.contains(|letter: char| letter.is_ascii_uppercase())
        } else {
            ignores_case
        };
        Pattern::new(&source, ignores_case || flags.contains('i')).map(Some)
    }

    /// Makes this what `n` looks for.
    pub fn set_query(
        &mut self,
        typed: &str,
        ignores_case: bool,
        smart_case: bool,
    ) -> Result<Option<Rc<Pattern>>, Unreadable> {
        if typed.is_empty() {
            return Ok(None);
        }
        let Some(pattern) = self.read_query(typed, ignores_case, smart_case)? else {
            return Ok(None);
        };
        let pattern = Rc::new(pattern);
        self.highlight_soon(&pattern);
        if self
            .shared
            .query
            .as_ref()
            .is_none_or(|before| !before.is_same(&pattern))
        {
            self.shared.query = Some(pattern.clone());
        }
        Ok(Some(pattern))
    }

    pub fn process_search(&mut self, forward: bool, query: Query) -> Outcome<()> {
        self.shared.is_reversed = !forward;
        self.vim.state.has_searched = true;
        let whole = match query {
            Query::Prompt if self.shared.macros.is_playing => {
                let typed = self.shared.macros.queries.pop_front().unwrap_or_default();
                return self.search_for(&typed, false);
            }
            Query::Prompt => {
                self.ask_query(forward);
                return Ok(());
            }
            Query::Word { whole } => whole,
        };
        let kind = WordKind {
            no_signs: true,
            ..WordKind::default()
        };
        let word = self.word_at(kind, None).map(|word| (word, true));
        let word = word.or_else(|| {
            let word = self.word_at(WordKind::default(), None);
            word.map(|word| (word, false))
        });
        let Some(((start, end), is_word)) = word else {
            self.notify("No word under cursor".to_owned());
            self.clear_input();
            return Ok(());
        };
        let word = self.range_text(start, end);
        let typed = if is_word && whole {
            format!("\\b{word}\\b")
        } else {
            escaped(&word)
        };
        self.shared.jumps.before_word = Some(self.head());
        self.set_caret(start);
        self.search_for(&typed, false)
    }

    pub fn search_for(&mut self, typed: &str, smart_case: bool) -> Outcome<()> {
        self.shared.searched.push(typed);
        self.shared.searched.reset();
        if self.set_query(typed, true, smart_case).is_err() {
            self.notify(format!("Invalid regex: {typed}"));
            self.clear_input();
            return Ok(());
        }
        let args = MotionArgs {
            forward: true,
            to_jump_list: true,
            ..MotionArgs::default()
        };
        self.process_motion(Motion::ToMatch, args)
    }
}
