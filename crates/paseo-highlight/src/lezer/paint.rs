use std::ops::Range;

use super::Tree;
use super::grammar::{Mode, Rule};
use crate::{Style, Styles};

/// Gives `put` the styled stretches of `range`, in order.
pub fn paint(tree: &Tree, range: Range<usize>, put: &mut dyn FnMut(Range<usize>, &Styles)) {
    let mut painter = Painter {
        tree,
        at: range.start,
        styles: None,
        put,
    };
    painter.paint(&range);
    painter.flush(range.end);
}

struct Painter<'a> {
    tree: &'a Tree,
    /// Everything before this place is done.
    at: usize,
    /// The styles from there on.
    styles: Option<Styles>,
    put: &'a mut dyn FnMut(Range<usize>, &Styles),
}

fn joined(outer: Option<&Styles>, inner: &[Style]) -> Option<Styles> {
    inner
        .iter()
        .fold(outer.cloned(), |styles, style| match styles {
            Some(styles) => Some(styles.with(*style)),
            None => Some((*style).into()),
        })
}

impl Painter<'_> {
    fn start(&mut self, at: usize, styles: &Option<Styles>) {
        if *styles != self.styles {
            self.flush(at);
            self.at = self.at.max(at);
            self.styles.clone_from(styles);
        }
    }

    fn flush(&mut self, to: usize) {
        if let Some(styles) = self.styles.as_ref().filter(|_| to > self.at) {
            (self.put)(self.at..to, styles);
        }
    }

    fn rule(&self, part: usize) -> Option<&'static Rule> {
        self.tree.parts[part].node.rules.iter().find(|rule| {
            let mut around = self.tree.parts[part].around;
            rule.parents.iter().rev().all(|name| {
                let Some(parent) = around else { return false };
                around = self.tree.parts[parent].around;
                name.is_empty() || *name == self.tree.parts[parent].node.name
            })
        })
    }

    /// Goes through all parts without recursion, because code can be nested deeply.
    fn paint(&mut self, range: &Range<usize>) {
        let mut open: Vec<Open> = Vec::new();
        self.enter(0, range.clone(), None, &mut open);
        while let Some(around) = open.last_mut() {
            if let Some(end) = around.entered.take() {
                let styles = around.styles.clone();
                self.start(end, &styles);
                continue;
            }
            let entered = match &mut around.gaps {
                Some(gaps) => gaps.next(self.tree, &around.range, &mut around.next),
                None => around.next_child(self.tree),
            };
            match entered {
                Some(Enter::Child { part, range, end }) => {
                    around.entered = Some(end);
                    let inherited = around.inherited.clone();
                    self.enter(part, range, inherited, &mut open);
                }
                Some(Enter::Overlay { top, range }) => {
                    around.entered = Some(range.end);
                    self.enter(top, range, None, &mut open);
                }
                None => {
                    open.pop();
                }
            }
        }
    }

    fn enter(
        &mut self,
        index: usize,
        range: Range<usize>,
        inherited: Option<Styles>,
        open: &mut Vec<Open>,
    ) {
        let part = self.tree.parts[index];
        if part.start >= range.end || part.end <= range.start {
            return;
        }
        let rule = self.rule(index);
        let styles = joined(inherited.as_ref(), rule.map_or(&[][..], |rule| rule.styles));
        self.start(range.start.max(part.start), &styles);
        let mode = rule.map_or(Mode::Normal, |rule| rule.mode);
        let is_open = mode != Mode::Opaque;
        let overlay = self.tree.overlays.get(&index).filter(|_| is_open);
        open.push(Open {
            next: part.first_child.filter(|_| is_open),
            gaps: overlay.map(|_| Gaps {
                host: index,
                place: 0,
                start: part.start,
            }),
            range,
            entered: None,
            inherited: if mode == Mode::Inherit {
                styles.clone()
            } else {
                inherited
            },
            styles,
        });
    }
}

/// A part that is being painted.
struct Open {
    /// Only this much of it is painted.
    range: Range<usize>,
    next: Option<usize>,
    gaps: Option<Gaps>,
    /// Where the part in it that was painted last ends, until the styles from there on are set again.
    entered: Option<usize>,
    styles: Option<Styles>,
    /// What the parts in it add their own styles to.
    inherited: Option<Styles>,
}

/// What to paint next in a part.
enum Enter {
    Child {
        part: usize,
        range: Range<usize>,
        end: usize,
    },
    Overlay {
        top: usize,
        range: Range<usize>,
    },
}

impl Open {
    fn next_child(&mut self, tree: &Tree) -> Option<Enter> {
        let Range { start, end } = self.range;
        while let Some(child) = self.next {
            let part = &tree.parts[child];
            if part.start >= end {
                break;
            }
            self.next = part.next;
            if part.end > start {
                return Some(Enter::Child {
                    part: child,
                    range: start..end,
                    end: end.min(part.end),
                });
            }
        }
        self.next = None;
        None
    }
}

/// Goes through a part that has code in another language in some places. Its own parts are only painted in the
/// gaps between them.
struct Gaps {
    host: usize,
    /// The place that comes after the gap.
    place: usize,
    /// Where the gap starts.
    start: usize,
}

impl Gaps {
    fn next(
        &mut self,
        tree: &Tree,
        range: &Range<usize>,
        child: &mut Option<usize>,
    ) -> Option<Enter> {
        let overlay = &tree.overlays[&self.host];
        loop {
            let place = overlay.ranges.get(self.place);
            let gap_end = place.map_or(tree.parts[self.host].end, |place| place.start);
            let (start, end) = (range.start.max(self.start), range.end.min(gap_end));
            while let Some(index) = child.filter(|_| start < end) {
                let part = &tree.parts[index];
                if part.start >= end {
                    break;
                }
                // A part that goes on after the gap is painted there too.
                if part.end >= gap_end {
                    self.start = gap_end;
                } else {
                    *child = part.next;
                }
                if part.end > start {
                    return Some(Enter::Child {
                        part: index,
                        range: start..end,
                        end: end.min(part.end),
                    });
                }
            }
            let place = place.filter(|place| place.start <= range.end)?;
            self.place += 1;
            self.start = place.end;
            if place.end > range.start {
                return Some(Enter::Overlay {
                    top: overlay.top,
                    range: range.start.max(place.start)..range.end.min(place.end),
                });
            }
        }
    }
}
