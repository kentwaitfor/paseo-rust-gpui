use std::collections::VecDeque;
use std::ops::Range;
use std::rc::Rc;

use super::Tree;
use super::parse::Parse;

/// Reads code into a tree, a step at a time.
pub trait ReadTree {
    /// Reads one more token. Returns the tree at the end.
    fn advance(&mut self) -> Option<Tree>;

    /// Reads only as far as this place and a little more.
    fn stop_at(&mut self, pos: usize);
}

impl<C: Clone> ReadTree for Parse<C> {
    fn advance(&mut self) -> Option<Tree> {
        Parse::advance(self)
    }

    fn stop_at(&mut self, pos: usize) {
        Parse::stop_at(self, pos);
    }
}

/// A part of a tree, for looking at it.
#[derive(Clone, Copy)]
pub struct At<'a> {
    tree: &'a Tree,
    part: usize,
}

impl<'a> At<'a> {
    pub fn name(self) -> &'static str {
        self.tree.parts[self.part].node.name
    }

    pub fn range(self) -> Range<usize> {
        let part = &self.tree.parts[self.part];
        part.start..part.end
    }

    pub fn children(self) -> impl Iterator<Item = At<'a>> {
        let tree = self.tree;
        let first = tree.parts[self.part].first_child;
        std::iter::successors(first, move |part| tree.parts[*part].next)
            .map(move |part| At { tree, part })
    }

    pub fn child(self, name: &str) -> Option<At<'a>> {
        self.children().find(|child| child.name() == name)
    }
}

/// Starts to read these parts of a text in some language.
pub type Start = fn(Rc<[u16]>, Vec<Range<usize>>) -> Box<dyn ReadTree>;

/// Code in another language in a part of a tree.
pub struct Nested {
    pub start: Start,
    /// Where the code is. If there is nothing here, it is the whole part, and takes its place.
    pub overlay: Option<Vec<Range<usize>>>,
}

/// Finds out whether a part has code in another language. It gets the part, the one around it and the text.
pub type FindNested = fn(At, Option<At>, &[u16]) -> Option<Nested>;

struct Inner {
    host: usize,
    overlay: Option<Vec<Range<usize>>>,
    reading: Box<dyn ReadTree>,
}

/// Reads code that has other languages in it, such as a script in a page.
pub struct Mixed {
    text: Rc<[u16]>,
    find: FindNested,
    /// Reads the outer language, until there is a tree.
    base: Box<dyn ReadTree>,
    tree: Option<Tree>,
    inner: VecDeque<Inner>,
    stop_at: Option<usize>,
}

impl Mixed {
    pub fn new(base: Box<dyn ReadTree>, text: Rc<[u16]>, find: FindNested) -> Self {
        Self {
            text,
            find,
            base,
            tree: None,
            inner: VecDeque::new(),
            stop_at: None,
        }
    }

    /// Goes through the tree in order and starts to read what is nested in it.
    fn start_inner(&mut self, tree: &mut Tree) {
        let mut around: Vec<usize> = Vec::new();
        let mut next = Some(0);
        loop {
            let Some(index) = next else {
                let Some(outer) = around.pop() else { return };
                next = tree.parts[outer].next;
                continue;
            };
            let part = tree.parts[index];
            next = part.next;
            if self.stop_at.is_some_and(|end| part.start >= end) {
                continue;
            }
            let at = |part| At { tree, part };
            let nested = (self.find)(at(index), around.last().map(|part| at(*part)), &self.text)
                .filter(|nested| part.start < part.end || nested.overlay.is_none());
            if let Some(Nested { start, overlay }) = nested {
                tree.unpack(&around, index);
                let whole = part.start..part.end;
                let ranges = overlay.clone().unwrap_or_else(|| vec![whole]);
                let is_whole = overlay.is_none();
                let mut reading = start(Rc::clone(&self.text), ranges);
                if let Some(end) = self.stop_at {
                    reading.stop_at(end);
                }
                self.inner.push_back(Inner {
                    host: index,
                    overlay,
                    reading,
                });
                if is_whole {
                    continue;
                }
            }
            if part.first_child.is_some() {
                around.push(index);
                next = part.first_child;
            }
        }
    }
}

impl ReadTree for Mixed {
    fn advance(&mut self) -> Option<Tree> {
        let Some(tree) = &mut self.tree else {
            let mut tree = self.base.advance()?;
            self.start_inner(&mut tree);
            self.tree = Some(tree);
            return None;
        };
        let Some(inner) = self.inner.front_mut() else {
            tree.mistake_parents();
            return self.tree.take();
        };
        let done = inner.reading.advance()?;
        if let Some(Inner { host, overlay, .. }) = self.inner.pop_front() {
            tree.mount(host, overlay, done);
        }
        None
    }

    fn stop_at(&mut self, pos: usize) {
        self.stop_at = Some(pos);
        self.base.stop_at(pos);
        for inner in &mut self.inner {
            inner.reading.stop_at(pos);
        }
    }
}
