use std::cell::RefCell;
use std::rc::Rc;

use super::grammar::{Action, ERROR, Grammar};
use super::parse::Shared;

/// How far from its end a token may look before the parser remembers it.
pub(super) const MARGIN: usize = 25;
const MIN_BIG_REDUCTION: usize = 2000;
const MAX_NEXT: usize = 4;
const MAX_INSERT_DEPTH: usize = 100;
const DAMPEN_INSERT_DEPTH: usize = 40;

/// A node that the parser made. It covers the `size - 1` records before it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Record {
    pub term: u32,
    pub start: usize,
    pub end: usize,
    /// Negative for notes that are not nodes.
    pub size: isize,
}

const CONTEXT_NOTE: isize = -3;
const LOOK_AHEAD_NOTE: isize = -4;

/// The records of a stack. A stack that splits off shares the ones from before with its parent, and Lezer can
/// still change the last of them from either side.
pub(super) struct Records {
    own: RefCell<Vec<Record>>,
    /// How many records come before the own ones.
    base: usize,
    parent: Option<Rc<Records>>,
}

impl Records {
    fn total(&self) -> usize {
        self.base + self.own.borrow().len()
    }

    /// All records up to the end of these, the first one first.
    pub fn collect(&self) -> Vec<Record> {
        let mut parts = vec![self.own.borrow().clone()];
        let mut current = self;
        while let Some(parent) = &current.parent {
            parts.push(parent.own.borrow()[..current.base - parent.base].to_vec());
            current = parent;
        }
        parts.into_iter().rev().flatten().collect()
    }
}

/// Frees the parents in a loop. The usual way would call itself for each of them, and there can be thousands.
impl Drop for Records {
    fn drop(&mut self) {
        let mut parent = self.parent.take();
        while let Some(mut records) = parent.and_then(|records| Rc::try_unwrap(records).ok()) {
            parent = records.parent.take();
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Frame {
    state: u32,
    start: usize,
    records: usize,
}

/// One way to read the code so far. Where several are possible, the parser follows several stacks.
pub(super) struct Stack<C> {
    frames: Vec<Frame>,
    pub state: u32,
    /// Where the next reduction ends. It is before `pos` if spaces and comments follow.
    pub reduce_pos: usize,
    pub pos: usize,
    pub score: i32,
    pub records: Rc<Records>,
    context: Option<(C, u32)>,
    look_ahead: usize,
}

/// A stack as tokenizers see it.
pub struct View<'a, C: 'static> {
    pub(super) stack: &'a Stack<C>,
    pub(super) grammar: &'a Grammar<C>,
}

impl<C: Clone> View<'_, C> {
    pub fn pos(&self) -> usize {
        self.stack.pos
    }

    /// What the grammar's tracker remembers.
    pub fn context(&self) -> &C {
        &self
            .stack
            .context
            .as_ref()
            .expect("a grammar that asks for a context has a tracker")
            .0
    }

    /// Whether a dialect is on, by its place in the grammar's list.
    pub fn has_dialect(&self, index: usize) -> bool {
        self.grammar.has_dialect(index)
    }

    /// Whether `term` could come next, perhaps after some reductions.
    pub fn can_shift(&self, term: u16) -> bool {
        let mut state = self.stack.state;
        let mut pushed: Vec<u32> = Vec::new();
        let mut base = self.stack.frames.len();
        loop {
            let action = self
                .grammar
                .default_reduce(state)
                .or_else(|| self.grammar.action_for(state, term));
            let Some(action) = action else { return false };
            if !action.is_reduce() {
                return true;
            }
            if action.depth() == 0 {
                pushed.push(state);
                base += 1;
            } else {
                base = base.saturating_sub(action.depth() - 1);
            }
            // Lezer adds new states at the end, even if the base went back before.
            let frames = &self.stack.frames;
            let below = match base.checked_sub(1) {
                Some(index) if index < frames.len() => frames[index].state,
                Some(index) => pushed
                    .get(index - frames.len())
                    .copied()
                    .unwrap_or(u32::MAX),
                None => u32::MAX,
            };
            match self.grammar.goto(below, action.value(), true) {
                Some(next) => state = next,
                None => return false,
            }
        }
    }
}

impl<C: Clone> Stack<C> {
    pub fn start(grammar: &Grammar<C>, pos: usize) -> Self {
        let context = grammar.spec.tracker.as_ref().map(|tracker| {
            let start = (tracker.start)();
            let hash = tracker.hash.map_or(0, |hash| hash(&start));
            (start, hash)
        });
        Self {
            frames: Vec::new(),
            state: u32::from(grammar.top.0),
            reduce_pos: pos,
            pos,
            score: 0,
            records: Rc::new(Records {
                own: RefCell::default(),
                base: 0,
                parent: None,
            }),
            context,
            look_ahead: 0,
        }
    }

    pub fn depth(&self) -> usize {
        self.frames.len()
    }

    /// Where the topmost finished part starts.
    pub fn top_start(&self) -> Option<usize> {
        self.frames.last().map(|frame| frame.start)
    }

    pub fn own_records(&self) -> usize {
        self.records.own.borrow().len()
    }

    pub fn context_hash(&self) -> u32 {
        self.context.as_ref().map_or(0, |(_, hash)| *hash)
    }

    fn push_state(&mut self, state: u32, start: usize) {
        self.frames.push(Frame {
            state: self.state,
            start,
            records: self.records.total(),
        });
        self.state = state;
    }

    fn state_under(&self, base: usize) -> u32 {
        base.checked_sub(1)
            .map_or(u32::MAX, |index| self.frames[index].state)
    }

    pub fn reduce(&mut self, shared: &mut Shared<C>, action: Action) {
        let grammar = shared.grammar;
        let (depth, term) = (action.depth(), action.value());
        let looked_ahead = self.reduce_pos + MARGIN < self.pos && self.set_look_ahead(self.pos);
        self.score += grammar.precedence(term);
        if depth == 0 {
            // Adds something without taking anything off.
            let next = grammar.goto(self.state, term, true).unwrap_or(0);
            self.push_state(next, self.reduce_pos);
            if term < grammar.min_repeat() {
                let size = if looked_ahead { 2 } else { 1 };
                self.store(term, self.reduce_pos, self.reduce_pos, size, true);
            }
            self.reduce_context(shared, term, self.reduce_pos);
            return;
        }
        // Everything from here on goes away. When it stays in its state, two more frames do.
        let base = self
            .frames
            .len()
            .saturating_sub(depth - 1 + if action.stays() { 2 } else { 0 });
        let below = base.checked_sub(1).map(|index| self.frames[index]);
        let start = below.map_or(shared.input.ranges[0].start, |frame| frame.start);
        let size = self.reduce_pos.saturating_sub(start);
        let is_repeat = (grammar.min_repeat()..=grammar.max_node()).contains(&term);
        if size >= MIN_BIG_REDUCTION && !is_repeat {
            shared.big_reductions.add(start, size);
        }
        let count = self.records.total() - below.map_or(0, |frame| frame.records);
        if term < grammar.min_repeat() || action.repeats() {
            let end = if grammar.is_skipping(self.state) {
                self.pos
            } else {
                self.reduce_pos
            };
            self.store(term, start, end, count as isize + 1, true);
        }
        self.state = if action.stays() {
            self.frames[base].state
        } else {
            grammar
                .goto(self.state_under(base), term, true)
                .unwrap_or(0)
        };
        self.frames.truncate(base);
        self.reduce_context(shared, term, start);
    }

    /// Adds a record. If it must cover what came before, it goes under the skipped parts that follow its end.
    fn store(&mut self, term: u16, start: usize, end: usize, mut size: isize, must_sink: bool) {
        if term == ERROR
            && self
                .frames
                .last()
                .is_none_or(|frame| frame.records < self.records.total())
        {
            // Joins mistakes that touch each other, also if the last one is shared.
            let own = self.records.own.borrow().len();
            let (holder, top) = match &self.records.parent {
                Some(parent) if own == 0 => (parent, self.records.base - parent.base),
                _ => (&self.records, own),
            };
            let mut records = holder.own.borrow_mut();
            if let Some(last) = top.checked_sub(1).map(|index| &mut records[index])
                && last.term == u32::from(ERROR)
                && last.size >= 0
            {
                if start == end {
                    return;
                }
                if last.end >= start {
                    last.end = end;
                    return;
                }
            }
        }
        let mut records = self.records.own.borrow_mut();
        let mut index = records.len();
        if must_sink && self.pos != end {
            let has_node = records
                .last()
                .is_some_and(|last| last.term != u32::from(ERROR) || last.size < 0);
            if has_node
                && records
                    .iter()
                    .rev()
                    .take_while(|record| record.end > end)
                    .any(|record| record.size >= 0)
            {
                while index > 0 && records[index - 1].end > end {
                    index -= 1;
                    if size > 1 {
                        size -= 1;
                    }
                }
            }
        }
        records.insert(
            index,
            Record {
                term: u32::from(term),
                start,
                end,
                size,
            },
        );
    }

    fn append(&mut self, record: Record) {
        self.records.own.borrow_mut().push(record);
    }

    fn shift(
        &mut self,
        shared: &mut Shared<C>,
        action: Action,
        term: u16,
        start: usize,
        end: usize,
    ) {
        let grammar = shared.grammar;
        if action.goes_to() {
            self.push_state(u32::from(action.value()), self.pos);
            return;
        }
        self.pos = end;
        if !action.stays() {
            let next = u32::from(action.value());
            let is_skipped = grammar.is_skipping(next);
            if !is_skipped && (end > start || term <= grammar.max_node()) {
                self.reduce_pos = end;
            }
            self.push_state(
                next,
                if is_skipped {
                    start
                } else {
                    start.min(self.reduce_pos)
                },
            );
        }
        self.shift_context(shared, term, start);
        if term <= grammar.max_node() {
            self.append(Record {
                term: u32::from(term),
                start,
                end,
                size: 1,
            });
        }
    }

    pub fn apply(
        &mut self,
        shared: &mut Shared<C>,
        action: Action,
        term: u16,
        start: usize,
        end: usize,
    ) {
        if action.is_reduce() {
            self.reduce(shared, action);
        } else {
            self.shift(shared, action, term, start, end);
        }
    }

    /// A second stack that goes on from the same place.
    pub fn split(&self) -> Self {
        let own = self.records.own.borrow();
        // Skipped parts after the last reduction can still move, so the new stack gets its own.
        let skipped = own
            .iter()
            .rev()
            .take_while(|record| record.end > self.reduce_pos)
            .count();
        let kept = own.len() - skipped;
        let base = self.records.base + kept;
        let mut parent = Some(&self.records);
        while let Some(records) = parent.filter(|records| records.base == base) {
            parent = records.parent.as_ref();
        }
        let records = Records {
            own: RefCell::new(own[kept..].to_vec()),
            base,
            parent: parent.cloned(),
        };
        Self {
            frames: self.frames.clone(),
            state: self.state,
            reduce_pos: self.reduce_pos,
            pos: self.pos,
            score: self.score,
            records: Rc::new(records),
            context: self.context.clone(),
            look_ahead: self.look_ahead,
        }
    }

    /// Goes on as if the next token were not there.
    pub fn recover_by_delete(&mut self, grammar: &Grammar<C>, term: u16, end: usize) {
        let is_node = term <= grammar.max_node();
        if is_node {
            self.store(term, self.pos, end, 1, false);
        }
        self.store(ERROR, self.pos, end, if is_node { 2 } else { 1 }, false);
        self.pos = end;
        self.reduce_pos = end;
        self.score -= 190;
    }

    /// Up to four stacks that go on as if something were there that is missing.
    pub fn recover_by_insert(&self, shared: &mut Shared<C>, term: u16) -> Vec<Self> {
        let grammar = shared.grammar;
        if self.depth() >= MAX_INSERT_DEPTH {
            return Vec::new();
        }
        let mut next = grammar.next_states(self.state);
        if next.len() > MAX_NEXT || self.depth() >= DAMPEN_INSERT_DEPTH {
            let mut best: Vec<(u16, u32)> = next.clone();
            best.retain(|(_, state)| {
                *state != self.state && grammar.action_for(*state, term).is_some()
            });
            if self.depth() < DAMPEN_INSERT_DEPTH {
                for option in next {
                    if best.len() >= MAX_NEXT {
                        break;
                    }
                    if best.iter().all(|(_, state)| *state != option.1) {
                        best.push(option);
                    }
                }
            }
            next = best;
        }
        let others = next
            .into_iter()
            .filter(|(_, state)| *state != self.state)
            .take(MAX_NEXT);
        others
            .map(|(term, state)| {
                let mut stack = self.split();
                stack.push_state(state, self.pos);
                stack.store(ERROR, stack.pos, stack.pos, 1, true);
                stack.shift_context(shared, term, self.pos);
                stack.reduce_pos = self.pos;
                stack.score -= 200;
                stack
            })
            .collect()
    }

    /// Finishes the innermost open part, complete or not. False if that is not possible.
    pub fn force_reduce(&mut self, shared: &mut Shared<C>) -> bool {
        let grammar = shared.grammar;
        let mut reduce = grammar.forced_reduce(self.state);
        if !reduce.is_reduce() {
            return false;
        }
        if grammar.actions(self.state).all(|action| action != reduce) {
            if !self.can_reduce(grammar, reduce.depth(), reduce.value()) {
                let Some(other) = self.find_forced_reduction(grammar) else {
                    return false;
                };
                reduce = other;
            }
            self.store(ERROR, self.pos, self.pos, 1, true);
            self.score -= 100;
        }
        self.reduce_pos = self.pos;
        self.reduce(shared, reduce);
        true
    }

    fn can_reduce(&self, grammar: &Grammar<C>, depth: usize, term: u16) -> bool {
        let Some(target) = self.frames.len().checked_sub(depth) else {
            return false;
        };
        // With a depth of zero Lezer looks for a state past the end, and finds none.
        self.frames
            .get(target)
            .is_some_and(|frame| grammar.goto(frame.state, term, false).is_some())
    }

    /// Looks for something to finish in the states that can follow.
    fn find_forced_reduction(&self, grammar: &Grammar<C>) -> Option<Action> {
        let mut seen = vec![self.state];
        // The actions that are left in each state on the way.
        let mut open = vec![grammar.actions(self.state)];
        while let Some(actions) = open.last_mut() {
            let Some(action) = actions.next() else {
                open.pop();
                continue;
            };
            if action.stays() || action.goes_to() {
                continue;
            }
            if !action.is_reduce() {
                let next = u32::from(action.value());
                if !seen.contains(&next) {
                    seen.push(next);
                    open.push(grammar.actions(next));
                }
                continue;
            }
            let left = action.depth().checked_sub(open.len() - 1);
            if let Some(left) = left.filter(|left| *left > 1)
                && self.can_reduce(grammar, left, action.value())
            {
                return Some(Action::reduction(left, action.value()));
            }
        }
        None
    }

    /// Finishes everything that is open.
    pub fn force_all(&mut self, shared: &mut Shared<C>) {
        while !shared.grammar.is_accepting(self.state) {
            if !self.force_reduce(shared) {
                self.store(ERROR, self.pos, self.pos, 1, true);
                break;
            }
        }
    }

    /// Whether nothing at all can follow.
    pub fn is_dead_end(&self, grammar: &Grammar<C>) -> bool {
        self.depth() == 1 && grammar.has_no_actions(self.state)
    }

    /// Starts over after a dead end, and keeps what was read.
    pub fn restart(&mut self) {
        self.store(ERROR, self.pos, self.pos, 1, true);
        self.state = self.frames[0].state;
        self.frames.clear();
    }

    pub fn is_same_state(&self, other: &Self) -> bool {
        self.state == other.state
            && self.frames.len() == other.frames.len()
            && self
                .frames
                .iter()
                .zip(&other.frames)
                .all(|(one, two)| one.state == two.state)
    }

    fn shift_context(&mut self, shared: &mut Shared<C>, term: u16, start: usize) {
        if let Some(tracker) = &shared.grammar.spec.tracker {
            self.track(shared, tracker.shift, term, start);
        }
    }

    fn reduce_context(&mut self, shared: &mut Shared<C>, term: u16, start: usize) {
        if let Some(tracker) = &shared.grammar.spec.tracker {
            self.track(shared, tracker.reduce, term, start);
        }
    }

    fn track(
        &mut self,
        shared: &mut Shared<C>,
        update: super::grammar::Update<C>,
        term: u16,
        start: usize,
    ) {
        let Some((context, old_hash)) = &self.context else {
            return;
        };
        shared.input.go_to(start);
        let view = View {
            stack: self,
            grammar: shared.grammar,
        };
        let Some(context) = update(context, term, &mut shared.input, &view) else {
            return;
        };
        let tracker = shared.grammar.spec.tracker.as_ref();
        let hash = tracker
            .and_then(|tracker| tracker.hash)
            .map_or(0, |hash| hash(&context));
        if hash != *old_hash {
            self.note(CONTEXT_NOTE, *old_hash);
        }
        self.context = Some((context, hash));
    }

    fn note(&self, kind: isize, value: u32) {
        let mut records = self.records.own.borrow_mut();
        if records.last().is_none_or(|last| last.size != kind) {
            records.push(Record {
                term: value,
                start: self.pos,
                end: self.pos,
                size: kind,
            });
        }
    }

    pub fn set_look_ahead(&mut self, look_ahead: usize) -> bool {
        if look_ahead <= self.look_ahead {
            return false;
        }
        self.note(LOOK_AHEAD_NOTE, self.look_ahead as u32);
        self.look_ahead = look_ahead;
        true
    }
}
