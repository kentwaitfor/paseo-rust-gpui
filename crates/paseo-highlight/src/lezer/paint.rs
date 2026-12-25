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
        self.tree.node(part).rules.iter().find(|rule| {
            let mut around = self.tree.parts[part].around;
            rule.parents.iter().rev().all(|name| {
                let Some(parent) = around else { return false };
                around = self.tree.parts[parent].around;
                name.is_empty() || *name == self.tree.node(parent).name
            })
        })
    }

    /// Goes through all parts without recursion, because code can be nested deeply.
    fn paint(&mut self, range: &Range<usize>) {
        let mut open: Vec<Open> = Vec::new();
        self.enter(0, range, None, &mut open);
        while let Some(around) = open.last_mut() {
            let Some(child) = around.next else {
                open.pop();
                if let Some(around) = open.last() {
                    let styles = around.styles.clone();
                    self.start(range.end.min(around.child_end), &styles);
                }
                continue;
            };
            let part = self.tree.parts[child];
            around.next = part.next.filter(|_| part.start < range.end);
            if part.end <= range.start || part.start >= range.end {
                continue;
            }
            around.child_end = part.end;
            let inherited = around.inherited.clone();
            self.enter(child, range, inherited, &mut open);
        }
    }

    fn enter(
        &mut self,
        index: usize,
        range: &Range<usize>,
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
        open.push(Open {
            next: part.first_child.filter(|_| mode != Mode::Opaque),
            child_end: 0,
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
    next: Option<usize>,
    /// Where the part in it that is being painted ends.
    child_end: usize,
    styles: Option<Styles>,
    /// What the parts in it add their own styles to.
    inherited: Option<Styles>,
}
