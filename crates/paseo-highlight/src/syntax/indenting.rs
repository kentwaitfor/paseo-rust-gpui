use std::ops::Range;

use super::{Structure, Syntax};
use crate::languages::indenting::{Rule, rule};
use crate::lezer::{Index, Nodes, Side};

/// So much of a line is looked at.
const SEEN: usize = 100;

/// Which breaks are thought to be at a place already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    None,
    One,
    /// What is after the place goes in a line of its own.
    Two,
}

/// How far a line is indented.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Indent {
    /// As the line before the break is.
    Same,
    /// As wide as this part of the code, and so many steps more.
    After { code: Range<usize>, steps: usize },
}

struct Context<'a> {
    syntax: &'a Syntax,
    nodes: &'a Nodes,
    at: usize,
    breaks: Break,
}

impl Syntax {
    /// What is between the brackets around a place, if there are only spaces.
    pub fn between_brackets(&self, place: usize) -> Option<Range<usize>> {
        let at = self.code.unit(place);
        let units = &self.code.0;
        if let (Some(before), Some(after)) = (at.checked_sub(1), units.get(at))
            && ["()", "[]", "{}"].contains(&&*String::from_utf16_lossy(&[units[before], *after]))
        {
            return Some(place..place);
        }
        let Structure::Tree(nodes) = &self.structure else {
            return None;
        };
        let around = nodes.innermost(at, Side::Around);
        let before = nodes.child_before(around, at)?;
        let after = nodes.child_after(around, at)?;
        let between = nodes.range(before).end..nodes.range(after).start;
        let is_pair = nodes
            .kind(before)
            .closed_by
            .contains(&nodes.kind(after).name);
        let is_free = between.start <= at
            && at <= between.end
            && self.code.after_spaces(between.clone()) == between.end
            && self.code.line_end(between.start) >= between.end;
        (is_pair && is_free).then(|| self.code.places(between))
    }

    /// How far the line is indented that starts at a place, or after the breaks there.
    pub fn indent(&self, place: usize, breaks: Break) -> Indent {
        let nodes = match &self.structure {
            Structure::Tree(nodes) => nodes,
            // Then the original takes the code for read up to its start.
            Structure::Plain if place == 0 => return no_indent(),
            Structure::Plain | Structure::Tokens(_) => return Indent::Same,
        };
        let context = Context {
            syntax: self,
            nodes,
            at: self.code.unit(place),
            breaks,
        };
        context.indent()
    }
}

const fn no_indent() -> Indent {
    Indent::After {
        code: 0..0,
        steps: 0,
    }
}

impl Context<'_> {
    fn indent(&self) -> Indent {
        let nodes = self.nodes;
        let mut around = nodes.stack(self.at, Side::Around);
        let before = nodes.resolve(
            nodes.innermost(self.at, Side::Before),
            self.at,
            Side::Around,
        );
        let inner = nodes.unfinished_before(before, self.at);
        let (outer, outer_kind) = (nodes.range(around[0]), nodes.kind(around[0]));
        let more = std::iter::once(inner).chain(nodes.parents(inner));
        let more = more.take_while(|part| {
            let range = nodes.range(*part);
            let is_same = range.start == outer.start && std::ptr::eq(nodes.kind(*part), outer_kind);
            range.start >= outer.start && range.end <= outer.end && !is_same
        });
        let mut stack: Vec<_> = more.collect();
        stack.append(&mut around);
        let indent = stack.into_iter().find_map(|part| self.indent_in(part));
        indent.unwrap_or(no_indent())
    }

    /// How far a line in this part is indented, if the part says something about it.
    fn indent_in(&self, part: Index) -> Option<Indent> {
        let nodes = self.nodes;
        let own = self
            .syntax
            .language
            .and_then(|language| rule(language, nodes.kind(part).name));
        match own {
            Some(Rule::Continued { except }) => {
                let steps = usize::from(!except(&self.text_after()));
                return Some(self.as_line_of(part, steps));
            }
            Some(Rule::Delimited { closing, aligns }) => {
                let after = self.text_after();
                let closes = after
                    .trim_start_matches(super::is_space)
                    .starts_with(closing);
                return Some(self.delimited(part, aligns, closes));
            }
            None => {}
        }
        let first = nodes.children(part).next();
        let closing = first.map_or(&[][..], |first| nodes.kind(first).closed_by);
        if closing.is_empty() {
            return nodes.parent(part).is_none().then(no_indent);
        }
        let last = nodes.children(part).last();
        let last = last.filter(|last| closing.contains(&nodes.kind(*last).name));
        let end = last.filter(|_| self.breaks != Break::Two);
        let after = self.after(self.at);
        let next = self.syntax.code.after_spaces(after);
        let closes = end.is_some_and(|end| nodes.range(end).start == next);
        Some(self.delimited(part, true, closes))
    }

    fn delimited(&self, part: Index, aligns: bool, closes: bool) -> Indent {
        let aligned = self.aligned(part).filter(|_| aligns);
        let Some((open, content)) = aligned else {
            return self.as_line_of(part, usize::from(!closes));
        };
        let to = if closes { open } else { content };
        let code = &self.syntax.code;
        let line = code.line_start(to);
        // The line starts at the break, if that comes before.
        let start = match self.breaks {
            Break::None => line,
            _ if line <= self.at && self.at <= to => self.at,
            _ => line,
        };
        Indent::After {
            code: code.places(start..to),
            steps: 0,
        }
    }

    /// The rest of the line, as far as it is looked at.
    fn after(&self, at: usize) -> Range<usize> {
        if self.breaks == Break::Two {
            return at..at;
        }
        at..self.syntax.code.line_end(at).min(at + SEEN)
    }

    fn text_after(&self) -> String {
        self.syntax.code.text(self.after(self.at))
    }

    /// The place of the opening bracket and of what comes after it in the same line, if anything does.
    fn aligned(&self, part: Index) -> Option<(usize, usize)> {
        let (nodes, code) = (self.nodes, &self.syntax.code);
        let open = nodes.child_after(part, nodes.range(part).start)?;
        let open = nodes.range(open);
        let line_end = code.line_end(open.start);
        let end = match self.breaks {
            Break::None => line_end,
            _ if self.at <= code.line_start(open.start) => line_end,
            _ => line_end.min(self.at),
        };
        let mut at = open.end;
        loop {
            let next = nodes.child_after(part, at)?;
            let range = nodes.range(next);
            if nodes.kind(next).is_skipped {
                at = range.end;
                continue;
            }
            let rest = &code.0[open.end..line_end.max(open.end)];
            let spaces = rest.iter().take_while(|unit| **unit == u16::from(b' '));
            return (range.start < end).then(|| (open.start, open.end + spaces.count()));
        }
    }

    /// As the line in which a part starts. If that line starts in something else, it is the line where that starts.
    fn as_line_of(&self, part: Index, steps: usize) -> Indent {
        let (nodes, code) = (self.nodes, &self.syntax.code);
        let mut line = code.line_start(nodes.range(part).start);
        loop {
            let mut there = nodes.resolve(part, line, Side::Around);
            while let Some(parent) = nodes.parent(there)
                && nodes.range(parent).start == nodes.range(there).start
            {
                there = parent;
            }
            if there == part || nodes.parents(part).any(|parent| parent == there) {
                break;
            }
            line = code.line_start(nodes.range(there).start);
        }
        let mut end = code.line_end(line);
        if self.breaks != Break::None && line <= self.at && self.at <= end {
            // Before the break, or else after it.
            end = match self.breaks {
                Break::Two if self.at == line => line,
                _ if self.at == line => end,
                _ => self.at,
            };
        }
        Indent::After {
            code: code.places(line..code.after_spaces(line..end)),
            steps,
        }
    }
}
