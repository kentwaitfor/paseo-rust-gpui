use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::grammar::{Grammar, Node};
use super::stack::Record;

/// Lezer keeps neighbors that are together shorter than this in a list of numbers, and the others as objects.
const BUFFER_LENGTH: usize = 1024;
/// Below this depth, only the smallest parts are kept.
const MAX_DEPTH: usize = 2501;

/// A part of the code, and where its parts are in the list of all.
#[derive(Clone, Copy)]
pub(super) struct Part {
    pub node: &'static Node,
    pub start: usize,
    pub end: usize,
    /// The part that Lezer takes for the one around this part. See [`Tree::mistake_parents`].
    pub around: Option<usize>,
    pub first_child: Option<usize>,
    pub next: Option<usize>,
    /// Whether it is in a list of numbers.
    is_buffered: bool,
}

/// What the parser made of the code. Only parts with a name are in it, and the first one is the whole.
pub struct Tree {
    pub(super) parts: Vec<Part>,
    /// Code in other languages that lies over parts, by the part.
    pub(super) overlays: HashMap<usize, Overlay>,
    /// The parts in whose place code in another language is.
    pub(super) mounted: HashSet<usize>,
}

/// Code in another language, in some places of a part.
pub(super) struct Overlay {
    pub ranges: Vec<Range<usize>>,
    /// The part that is all of this code.
    pub top: usize,
}

/// Records that are still to be read, all of which are in one part. They are read backwards, so that a part comes
/// before what is in it.
struct Open {
    part: usize,
    first: usize,
    /// The kind of repeat that they stand in, if any.
    repeat: Option<u32>,
    depth: usize,
}

/// A list of numbers that Lezer would make.
#[derive(Clone, Copy, Default)]
struct Buffer {
    /// How many records are for it, and how many of them it has room for.
    size: usize,
    nodes: usize,
    start: usize,
}

struct Builder<'a> {
    records: &'a [Record],
    nodes: &'static [Node],
    min_repeat: u32,
    parts: Vec<Part>,
}

impl Tree {
    pub(super) fn build<C>(
        records: &[Record],
        grammar: &Grammar<C>,
        start: usize,
        end: usize,
    ) -> Self {
        Self::of_records(records, grammar.spec.nodes, grammar.top.1, start..end)
    }

    fn of_records(
        records: &[Record],
        nodes: &'static [Node],
        top: u16,
        range: Range<usize>,
    ) -> Self {
        let mut builder = Builder {
            records,
            nodes,
            min_repeat: nodes.len() as u32,
            parts: Vec::new(),
        };
        builder.parts.push(Part {
            node: &nodes[usize::from(top)],
            start: range.start,
            end: range.end,
            around: None,
            first_child: None,
            next: None,
            is_buffered: false,
        });
        builder.read();
        let mut tree = Self {
            parts: builder.parts,
            overlays: HashMap::new(),
            mounted: HashSet::new(),
        };
        tree.mistake_parents();
        tree
    }

    /// Lezer's cursor doesn't notice when it goes from an object to a list of numbers after it. It then looks for
    /// the parts around in the object before. That changes some colors, so it is done here too.
    pub(super) fn mistake_parents(&mut self) {
        for parent in 0..self.parts.len() {
            if self.parts[parent].is_buffered {
                continue;
            }
            let mut last = parent;
            let mut next = self.parts[parent].first_child;
            while let Some(child) = next {
                if self.parts[child].is_buffered {
                    self.parts[child].around = Some(last);
                } else {
                    self.parts[child].around = Some(parent);
                    last = child;
                }
                next = self.parts[child].next;
            }
        }
    }

    /// Makes a part an object, if it is in a list of numbers. The ones around it, the last of which is the closest,
    /// then have to be objects too.
    pub(super) fn unpack(&mut self, around: &[usize], part: usize) {
        for index in std::iter::once(&part).chain(around.iter().rev()) {
            if !std::mem::take(&mut self.parts[*index].is_buffered) {
                break;
            }
        }
    }

    /// Adds code in another language: in the place of a part, or in some places over it.
    pub(super) fn mount(
        &mut self,
        host: usize,
        overlay: Option<Vec<Range<usize>>>,
        mut inner: Tree,
    ) {
        let first = self.parts.len();
        let is_whole = overlay.is_none();
        let moved = |index| match index {
            0 if is_whole => host,
            _ => first + index,
        };
        for part in &mut inner.parts {
            part.around = part.around.map(moved);
            part.first_child = part.first_child.map(moved);
            part.next = part.next.map(moved);
        }
        if let Some(ranges) = overlay {
            inner.parts[0].around = Some(host);
            self.overlays.insert(host, Overlay { ranges, top: first });
        } else {
            self.mounted.insert(host);
            let Part { around, next, .. } = self.parts[host];
            self.parts[host] = Part {
                around,
                next,
                ..inner.parts[0]
            };
        }
        self.parts.append(&mut inner.parts);
    }
}

impl Builder<'_> {
    fn read(&mut self) {
        let mut at = self.records.len();
        let mut open = vec![Open {
            part: 0,
            first: 0,
            repeat: None,
            depth: 0,
        }];
        while let Some(around) = open.last() {
            let &Open {
                part,
                first,
                repeat,
                depth,
            } = around;
            if at <= first {
                open.pop();
                continue;
            }
            let record = self.records[at - 1];
            let is_same_repeat = record.size >= 0 && Some(record.term) == repeat;
            if is_same_repeat {
                at -= 1;
            } else if depth > MAX_DEPTH {
                at = self.read_smallest(first, at, part);
            } else if record.size < 0 {
                at -= 1;
            } else if let Some(buffer) = self.buffer_size(at, first, repeat) {
                at = self.read_buffer(at, buffer, part);
            } else {
                let is_repeat = record.term >= self.min_repeat;
                open.push(Open {
                    part: if is_repeat {
                        part
                    } else {
                        self.add(record, part, false)
                    },
                    first: at.saturating_sub(record.size as usize),
                    repeat: is_repeat.then_some(record.term),
                    depth: depth + 1,
                });
                at -= 1;
            }
        }
    }

    /// Adds a part before the others in `parent`.
    fn add(&mut self, record: Record, parent: usize, is_buffered: bool) -> usize {
        let place = self.push(record, parent, is_buffered);
        self.parts[place].next = self.parts[parent].first_child.replace(place);
        place
    }

    fn push(&mut self, record: Record, around: usize, is_buffered: bool) -> usize {
        self.parts.push(Part {
            node: &self.nodes[record.term as usize],
            start: record.start,
            end: record.end,
            around: Some(around),
            first_child: None,
            next: None,
            is_buffered,
        });
        self.parts.len() - 1
    }

    /// Which records before `at` go in one list of numbers. None if it is less than two.
    fn buffer_size(&self, mut at: usize, first: usize, repeat: Option<u32>) -> Option<Buffer> {
        let last = self.records[at - 1];
        if last.end.saturating_sub(last.start) > BUFFER_LENGTH {
            return None;
        }
        let most = at - first;
        let mut buffer = Buffer::default();
        let mut found = Buffer::default();
        while at > first {
            let record = self.records[at - 1];
            if record.size >= 0 && Some(record.term) == repeat {
                found = buffer;
                buffer.size += 1;
                at -= 1;
                continue;
            }
            let size = record.size as usize;
            if record.size < 0 || size > at - first || record.start + BUFFER_LENGTH < last.end {
                break;
            }
            let records = &self.records[at - size..at];
            buffer.nodes += records.iter().filter(|record| self.is_node(record)).count();
            buffer.size += size;
            buffer.start = record.start;
            at -= size;
        }
        if repeat.is_none() || buffer.size == most {
            found = buffer;
        }
        (found.size > 1).then_some(found)
    }

    fn is_node(&self, record: &Record) -> bool {
        record.size >= 0 && record.term < self.min_repeat
    }

    /// Reads a list of numbers, and returns where the rest ends. In code with mistakes, a part can have more records
    /// in it than the list has room for. Then the first ones get lost.
    fn read_buffer(&mut self, end: usize, buffer: Buffer, parent: usize) -> usize {
        let mut at = end;
        // From the last to the first, each with its last part's place in this list.
        let mut nodes: Vec<(Record, usize)> = Vec::with_capacity(buffer.nodes);
        let mut open: Vec<(Record, usize, usize)> = Vec::new();
        loop {
            let first = open.last().map_or(end - buffer.size, |around| around.2);
            if at <= first {
                let Some((record, last, _)) = open.pop() else {
                    break;
                };
                nodes.push((record, last));
                continue;
            }
            let record = self.records[at - 1];
            if self.is_node(&record) {
                if record.size > 1 {
                    let first = at.saturating_sub(record.size as usize);
                    open.push((record, nodes.len(), first));
                } else {
                    nodes.push((record, nodes.len()));
                }
            }
            at -= 1;
        }
        nodes.truncate(buffer.nodes);
        // Read from the end, the list has each part before what is in it, and siblings in order.
        let after = self.parts[parent].first_child.take();
        let mut open: Vec<(usize, usize, Option<usize>)> = vec![(parent, 0, None)];
        for (index, (record, last)) in nodes.into_iter().enumerate().rev() {
            while open[open.len() - 1].1 > index {
                open.pop();
            }
            let top = open.len() - 1;
            let around = open[top].0;
            let before = open[top].2.replace(self.parts.len());
            let place = self.push(in_buffer(record, buffer.start), around, true);
            match before {
                Some(before) => self.parts[before].next = Some(place),
                None => self.parts[around].first_child = Some(place),
            }
            open.push((place, last, None));
        }
        match open[0].2 {
            Some(before) => self.parts[before].next = after,
            None => self.parts[parent].first_child = after,
        }
        at
    }

    /// Reads the smallest parts of about one list of numbers, and returns where the rest ends.
    fn read_smallest(&mut self, first: usize, end: usize, parent: usize) -> usize {
        let mut at = end;
        let mut stop = None;
        let mut leaves = Vec::new();
        while at > first {
            let record = self.records[at - 1];
            if record.size <= 1 {
                if record.start < *stop.get_or_insert(record.end.saturating_sub(BUFFER_LENGTH)) {
                    break;
                }
                leaves.push(record);
            }
            at -= 1;
        }
        let start = leaves.last().map_or(0, |leaf| leaf.start);
        for leaf in leaves {
            // Lezer takes its notes for parts here. It fails if there is no part with their number.
            if leaf.term < self.min_repeat {
                self.add(in_buffer(leaf, start), parent, true);
            }
        }
        at
    }
}

/// Lezer keeps places in 16 bits, counted from the start of the list. A part can begin before that, if spaces or a
/// comment moved out of it. Then its place is far too high, and it gets no color.
fn in_buffer(record: Record, start: usize) -> Record {
    let place = |pos: usize| start + usize::from(pos.wrapping_sub(start) as u16);
    Record {
        start: place(record.start),
        end: place(record.end),
        ..record
    }
}

/// A tree that is written block by block, for code that is read without a grammar.
pub struct Outline {
    nodes: &'static [Node],
    tree: Tree,
    /// The blocks that are not finished, and the last part in each.
    open: Vec<(usize, Option<usize>)>,
}

impl Outline {
    /// `top` is the kind of the whole tree.
    pub fn new(nodes: &'static [Node], top: u16) -> Self {
        Self {
            nodes,
            tree: Tree::of_records(&[], nodes, top, 0..0),
            open: vec![(0, None)],
        }
    }

    /// Starts a block, in which others can be.
    pub fn open(&mut self, kind: u16, start: usize) {
        let place = self.add(&[], kind, start..start);
        self.open.push((place, None));
    }

    /// Adds a block that is finished, with the records of what is in it.
    pub fn add(&mut self, records: &[Record], kind: u16, range: Range<usize>) -> usize {
        let mut block = Tree::of_records(records, self.nodes, kind, range);
        let parts = &mut self.tree.parts;
        let place = parts.len();
        let moved = |index| index + place;
        for part in &mut block.parts {
            part.around = part.around.map(moved);
            part.first_child = part.first_child.map(moved);
            part.next = part.next.map(moved);
        }
        let (around, last) = self.open.last_mut().expect("the whole tree is open");
        block.parts[0].around = Some(*around);
        match last.replace(place) {
            Some(last) => parts[last].next = Some(place),
            None => parts[*around].first_child = Some(place),
        }
        parts.append(&mut block.parts);
        place
    }

    /// Finishes the innermost block. It ends at `end`, or where the last block in it does.
    pub fn close(&mut self, end: usize) {
        let (block, last) = self.open.pop().expect("a block is open");
        let last = last.map_or(0, |last| self.tree.parts[last].end);
        self.tree.parts[block].end = end.max(last);
    }

    /// Takes the tree, when every block is finished.
    pub fn take(&mut self) -> Tree {
        std::mem::replace(self, Self::new(self.nodes, 0)).tree
    }
}
