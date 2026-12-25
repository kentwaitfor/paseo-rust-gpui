use std::ops::Range;

use super::Tree;
use super::grammar::Node;

/// Which end of a part may be at the place that is looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Before,
    /// It has to be inside.
    Around,
    After,
}

/// A tree in which one can go up, as with the nodes of Lezer.
pub struct Nodes {
    tree: Tree,
    /// The part around each one.
    parents: Vec<Option<usize>>,
}

/// One of the parts of [`Nodes`].
pub type Index = usize;

impl Nodes {
    pub fn new(tree: Tree) -> Self {
        let mut parents = vec![None; tree.parts.len()];
        let mut left = vec![0];
        while let Some(index) = left.pop() {
            let layer = tree.overlays.get(&index).map(|overlay| overlay.top);
            let first = tree.parts[index].first_child;
            let children = std::iter::successors(first, |child| tree.parts[*child].next);
            for child in layer.into_iter().chain(children) {
                parents[child] = Some(index);
                left.push(child);
            }
        }
        Self { tree, parents }
    }

    pub fn kind(&self, index: Index) -> &'static Node {
        self.tree.parts[index].node
    }

    pub fn range(&self, index: Index) -> Range<usize> {
        let part = &self.tree.parts[index];
        part.start..part.end
    }

    pub fn parent(&self, index: Index) -> Option<Index> {
        self.parents[index]
    }

    pub fn parents(&self, index: Index) -> impl Iterator<Item = Index> {
        std::iter::successors(self.parent(index), |index| self.parent(*index))
    }

    pub fn children(&self, index: Index) -> impl Iterator<Item = Index> {
        std::iter::successors(self.tree.parts[index].first_child, |child| {
            self.tree.parts[*child].next
        })
    }

    /// The part behind this one, in the same part.
    pub fn next(&self, index: Index) -> Option<Index> {
        self.tree.parts[index].next
    }

    /// Whether what is behind a place is in another language than the code around it.
    pub fn is_embedded(&self, at: usize) -> bool {
        let inner = self.innermost(at, Side::After);
        std::iter::once(inner)
            .chain(self.parents(inner))
            .any(|part| self.is_layer(part) || self.tree.mounted.contains(&part))
    }

    /// The first part in this one that ends after the place.
    pub fn child_after(&self, index: Index, at: usize) -> Option<Index> {
        self.children(index)
            .find(|child| self.range(*child).end > at)
    }

    /// The last part in this one that starts before the place.
    pub fn child_before(&self, index: Index, at: usize) -> Option<Index> {
        let children = self.children(index);
        children
            .filter(|child| self.range(*child).start < at)
            .last()
    }

    /// Whether it is all of the code in another language that lies over a part.
    fn is_layer(&self, index: Index) -> bool {
        let host = self.parents[index].and_then(|host| self.tree.overlays.get(&host));
        host.is_some_and(|overlay| overlay.top == index)
    }

    /// The part that lies closest around a place, also if it is in another language.
    pub fn innermost(&self, at: usize, side: Side) -> Index {
        self.enter(0, at, side, true)
    }

    fn enter(&self, mut index: Index, at: usize, side: Side, enters_layers: bool) -> Index {
        let has = |range: &Range<usize>| match side {
            Side::Before => range.start < at && at <= range.end,
            Side::Around => range.start < at && at < range.end,
            Side::After => range.start <= at && at < range.end,
        };
        loop {
            let layer = self.tree.overlays.get(&index);
            let layer = layer.filter(|layer| enters_layers && layer.ranges.iter().any(has));
            let inner = match layer {
                Some(layer) => Some(layer.top),
                None => self.children(index).find(|child| has(&self.range(*child))),
            };
            let Some(inner) = inner else { return index };
            index = inner;
        }
    }

    /// The closest part around another place, from this one on. It stays in the same language.
    pub fn resolve(&self, mut index: Index, at: usize, side: Side) -> Index {
        loop {
            let range = self.range(index);
            let is_beside = range.is_empty()
                || match side {
                    Side::Before => range.start >= at || range.end < at,
                    Side::Around => range.start >= at || range.end <= at,
                    Side::After => range.start > at || range.end <= at,
                };
            match self
                .parent(index)
                .filter(|_| is_beside && !self.is_layer(index))
            {
                Some(parent) => index = parent,
                None => return self.enter(index, at, side, false),
            }
        }
    }

    /// A part before the place that misses its end, or this one.
    pub fn unfinished_before(&self, index: Index, at: usize) -> Index {
        let mut found = index;
        let mut next = self.child_before(index, at);
        while let Some(part) = next {
            let Some(last) = self.children(part).last() else {
                break;
            };
            let range = self.range(last);
            if range.end != self.range(part).end {
                break;
            }
            if self.kind(last).is_error() && range.is_empty() {
                found = part;
                next = self
                    .children(part)
                    .take_while(|child| *child != last)
                    .last();
            } else {
                next = Some(last);
            }
        }
        found
    }

    /// All parts around a place, from the innermost on. It goes on in the code around code in another language.
    pub fn stack(&self, at: usize) -> Vec<Index> {
        let inner = self.innermost(at, Side::Around);
        let mut heads = vec![inner];
        let mut next = Some(inner);
        while let Some(part) = next {
            let parent = self.parent(part);
            if let Some(host) = parent.filter(|_| self.is_layer(part)) {
                heads.push(self.resolve(host, at, Side::Around));
                next = self.parent(host);
                continue;
            }
            if let Some(layer) = self.tree.overlays.get(&part) {
                let (first, last) = (layer.ranges.first(), layer.ranges.last());
                if first.is_some_and(|first| first.start <= at)
                    && last.is_some_and(|last| at <= last.end)
                {
                    heads.push(self.resolve(layer.top, at, Side::Around));
                }
            }
            next = parent;
        }
        let mut stack = Vec::new();
        while !heads.is_empty() {
            let mut pick = 0;
            for (index, head) in heads.iter().enumerate().skip(1) {
                let (head, picked) = (self.range(*head), self.range(heads[pick]));
                if head.start > picked.start || head.end < picked.end {
                    pick = index;
                }
            }
            let part = heads[pick];
            stack.push(part);
            match self.parent(part).filter(|_| !self.is_layer(part)) {
                Some(parent) => heads[pick] = parent,
                None => {
                    heads.remove(pick);
                }
            }
        }
        stack
    }
}
