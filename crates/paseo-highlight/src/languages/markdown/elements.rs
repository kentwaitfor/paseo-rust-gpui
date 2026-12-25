use super::nodes::Kind;
use crate::lezer::Record;

/// A part of a block, with the ones in it.
pub struct Element {
    pub kind: Kind,
    pub from: usize,
    pub to: usize,
    children: Vec<ElementId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElementId(usize);

/// All elements of a block. They are in one list, because they can be nested deeply.
#[derive(Default)]
pub struct Elements(Vec<Element>);

impl Elements {
    pub fn add(&mut self, kind: Kind, from: usize, to: usize) -> ElementId {
        self.add_with(kind, from, to, Vec::new())
    }

    pub fn add_with(
        &mut self,
        kind: Kind,
        from: usize,
        to: usize,
        children: Vec<ElementId>,
    ) -> ElementId {
        self.0.push(Element {
            kind,
            from,
            to,
            children,
        });
        ElementId(self.0.len() - 1)
    }

    pub fn get(&self, id: ElementId) -> &Element {
        &self.0[id.0]
    }

    pub fn get_mut(&mut self, id: ElementId) -> &mut Element {
        &mut self.0[id.0]
    }

    /// Adds the marks of the blocks around, which can be between the lines of any element.
    pub fn insert_marks(&mut self, elements: &mut Vec<ElementId>, marks: &[ElementId]) {
        let mut start = 0;
        for mark in marks {
            let (from, to) = (self.get(*mark).from, self.get(*mark).to);
            let place = |all: &Self, list: &[ElementId], start: usize| {
                let ends_before = |id: &&ElementId| all.get(**id).to < to;
                start + list[start..].iter().take_while(ends_before).count()
            };
            start = place(self, elements, start);
            let mut around = elements.get(start).copied();
            around = around.filter(|id| self.get(*id).from < from);
            let Some(mut element) = around else {
                elements.insert(start, *mark);
                start += 1;
                continue;
            };
            loop {
                let children = &self.get(element).children;
                let index = place(self, children, 0);
                match children.get(index) {
                    Some(child) if self.get(*child).from < from => element = *child,
                    _ => {
                        self.get_mut(element).children.insert(index, *mark);
                        break;
                    }
                }
            }
        }
    }

    /// Lists them as Lezer's trees are built: each after what is in it.
    pub fn records(&self, elements: &[ElementId]) -> Vec<Record> {
        let mut records: Vec<Record> = Vec::new();
        // An element with children comes twice: at last with the place where they start.
        let mut open: Vec<(ElementId, Option<usize>)> =
            elements.iter().rev().map(|id| (*id, None)).collect();
        while let Some((id, first)) = open.pop() {
            let element = self.get(id);
            if first.is_none() && !element.children.is_empty() {
                open.push((id, Some(records.len())));
                open.extend(element.children.iter().rev().map(|child| (*child, None)));
                continue;
            }
            let first = first.unwrap_or(records.len());
            records.push(Record {
                term: element.kind as u32,
                start: element.from,
                end: element.to,
                size: (records.len() - first + 1) as isize,
            });
        }
        records
    }
}
