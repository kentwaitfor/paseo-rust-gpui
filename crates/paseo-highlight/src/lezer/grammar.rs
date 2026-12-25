use super::{Input, View};
use crate::Style;

/// The end of a list in the tables.
pub(super) const END: u16 = 0xffff;
/// The list goes on somewhere else.
const NEXT: u16 = 1;
/// The list ends with what to do for all other terms.
const OTHER: u16 = 2;
pub(super) const ERROR: u16 = 0;

/// What the parser may do next, packed into bits by Lezer's generator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Action(pub u32);

impl Action {
    const REDUCE: u32 = 1 << 16;
    /// For a reduction, that it repeats. For a shift, that it goes to a state without taking the token.
    const REPEAT_OR_GOTO: u32 = 1 << 17;
    const STAY: u32 = 1 << 18;
    const DEPTH_SHIFT: u32 = 19;

    pub fn reduction(depth: usize, term: u16) -> Self {
        Self((depth as u32) << Self::DEPTH_SHIFT | Self::REDUCE | u32::from(term))
    }

    pub fn is_reduce(self) -> bool {
        self.0 & Self::REDUCE != 0
    }

    pub fn repeats(self) -> bool {
        self.0 & Self::REPEAT_OR_GOTO != 0
    }

    pub fn goes_to(self) -> bool {
        self.0 & Self::REPEAT_OR_GOTO != 0
    }

    pub fn stays(self) -> bool {
        self.0 & Self::STAY != 0
    }

    /// A term, or the next state of a shift.
    pub fn value(self) -> u16 {
        self.0 as u16
    }

    pub fn depth(self) -> usize {
        (self.0 >> Self::DEPTH_SHIFT) as usize
    }
}

/// A grammar as `compare/grammars.mjs` writes it. The long texts are encoded by Lezer's generator.
pub struct Spec<C: 'static> {
    pub states: &'static str,
    pub data: &'static str,
    pub goto: &'static str,
    pub tokens: &'static str,
    /// The kinds of nodes that have names. Their numbers are their places here.
    pub nodes: &'static [Node],
    /// Kinds that only gather repeated nodes follow the named ones.
    pub repeats: u16,
    pub max_term: u16,
    pub tokenizers: &'static [Tokenizer<C>],
    pub tracker: Option<Tracker<C>>,
    /// The state to start in, and the kind of the whole tree.
    pub top: (u16, u16),
    pub dialects: &'static [(&'static str, u16)],
    pub dynamic_precedences: &'static [(u16, i32)],
    pub specializers: &'static [(u16, Specializer<C>)],
    pub token_precedence: u16,
}

pub struct Node {
    pub name: &'static str,
    pub rules: &'static [Rule],
    /// The kinds that end what this one starts, such as `}` for `{`.
    pub closed_by: &'static [&'static str],
    /// The kinds that start what this one ends.
    pub opened_by: &'static [&'static str],
    /// It can stand anywhere, such as a comment.
    pub is_skipped: bool,
}

impl Node {
    pub const fn closed_by(mut self, names: &'static [&'static str]) -> Self {
        self.closed_by = names;
        self
    }

    pub const fn opened_by(mut self, names: &'static [&'static str]) -> Self {
        self.opened_by = names;
        self
    }

    pub const fn skipped(mut self) -> Self {
        self.is_skipped = true;
        self
    }

    /// Whether the parser made it because of a mistake in the code.
    pub fn is_error(&self) -> bool {
        self.name == "⚠"
    }
}

/// What a node looks like if its parents have these names, the closest last. An empty name stands for any.
pub struct Rule {
    pub parents: &'static [&'static str],
    pub mode: Mode,
    pub styles: &'static [Style],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The nodes inside have styles of their own.
    Normal,
    /// The nodes inside get this style too.
    Inherit,
    /// The nodes inside don't matter.
    Opaque,
}

pub const fn node(name: &'static str, rules: &'static [Rule]) -> Node {
    Node {
        name,
        rules,
        closed_by: &[],
        opened_by: &[],
        is_skipped: false,
    }
}

pub const fn rule(parents: &'static [&'static str], mode: Mode, styles: &'static [Style]) -> Rule {
    Rule {
        parents,
        mode,
        styles,
    }
}

type Read<C> = fn(&mut Input, &View<C>);

/// A tokenizer written by hand.
pub struct External<C: 'static> {
    pub read: Read<C>,
    /// Its answer depends on more than the place and the state.
    pub contextual: bool,
    /// It is asked even if an earlier one found something.
    pub fallback: bool,
    /// Later ones are asked even if this one found something.
    pub extend: bool,
}

pub enum Tokenizer<C: 'static> {
    /// One of the groups in the grammar's own table.
    Group(u8),
    /// A table of its own.
    Local {
        data: &'static str,
        precedence: u16,
        otherwise: Option<u16>,
    },
    External(External<C>),
}

pub enum Specializer<C: 'static> {
    /// Words with a meaning of their own. The lowest bit of the number says that the word stays a token too.
    Words(&'static [(&'static str, u32)]),
    External {
        find: fn(&str, &View<C>) -> Option<u16>,
        extend: bool,
    },
}

/// The new context, or none if it stays the same.
pub(super) type Update<C> = fn(&C, u16, &mut Input, &View<C>) -> Option<C>;

/// Remembers something about the code around, such as how far it is indented.
pub struct Tracker<C: 'static> {
    pub start: fn() -> C,
    pub shift: Update<C>,
    pub reduce: Update<C>,
    /// Tells contexts apart where the grammar asks for it.
    pub hash: Option<fn(&C) -> u32>,
}

/// A grammar that is ready for use, in one of its dialects.
pub struct Grammar<C: 'static> {
    pub(super) spec: &'static Spec<C>,
    pub(super) top: (u16, u16),
    states: Vec<u32>,
    pub(super) data: Vec<u16>,
    goto: Vec<u16>,
    pub(super) tokens: Vec<u16>,
    pub(super) local_tokens: Vec<Vec<u16>>,
    dialects: Vec<bool>,
    disabled: Vec<bool>,
}

/// Numbers that Lezer writes with 46 of the printable characters for each digit.
fn decode<T>(text: &str, convert: impl Fn(u32) -> T) -> Vec<T> {
    let mut numbers = Vec::new();
    let mut value = 0;
    for c in text.bytes() {
        if c == b'~' {
            numbers.push(convert(u32::from(END)));
            value = 0;
            continue;
        }
        let digit = u32::from(c) - 32 - u32::from(c >= 34) - u32::from(c >= 92);
        if digit >= 46 {
            numbers.push(convert(value + digit - 46));
            value = 0;
        } else {
            value = (value + digit) * 46;
        }
    }
    // The first one is the length.
    numbers.remove(0);
    numbers
}

fn decode_small(text: &str) -> Vec<u16> {
    decode(text, |number| number as u16)
}

impl<C> Grammar<C> {
    pub fn new(spec: &'static Spec<C>, dialects: &[&str]) -> Self {
        let data = decode_small(spec.data);
        let mut disabled = vec![false; usize::from(spec.max_term) + 1];
        for (_, terms) in spec
            .dialects
            .iter()
            .filter(|(name, _)| !dialects.contains(name))
        {
            for term in data[usize::from(*terms)..]
                .iter()
                .take_while(|term| **term != END)
            {
                disabled[usize::from(*term)] = true;
            }
        }
        let local_tokens = spec.tokenizers.iter().map(|tokenizer| match tokenizer {
            Tokenizer::Local { data, .. } => decode_small(data),
            _ => Vec::new(),
        });
        Self {
            spec,
            top: spec.top,
            states: decode(spec.states, |number| number),
            goto: decode_small(spec.goto),
            tokens: decode_small(spec.tokens),
            local_tokens: local_tokens.collect(),
            dialects: spec
                .dialects
                .iter()
                .map(|(name, _)| dialects.contains(name))
                .collect(),
            disabled,
            data,
        }
    }

    /// Reads the code as something else than a whole file. `top` is the state and the kind to start with.
    pub fn with_top(self, top: (u16, u16)) -> Self {
        Self { top, ..self }
    }

    pub(super) fn has_dialect(&self, index: usize) -> bool {
        self.dialects[index]
    }

    pub(super) fn allows(&self, term: u16) -> bool {
        !self.disabled[usize::from(term)]
    }

    pub(super) fn min_repeat(&self) -> u16 {
        self.spec.nodes.len() as u16
    }

    /// The highest number of a kind of node. Higher ones are tokens that leave no node.
    pub(super) fn max_node(&self) -> u16 {
        self.min_repeat() + self.spec.repeats - 1
    }

    pub(super) fn end_of_file(&self) -> u16 {
        self.max_node() + 1
    }

    pub(super) fn precedence(&self, term: u16) -> i32 {
        let known = self
            .spec
            .dynamic_precedences
            .iter()
            .find(|(known, _)| *known == term);
        known.map_or(0, |(_, precedence)| *precedence)
    }

    fn slot(&self, state: u32, slot: usize) -> u32 {
        self.states[state as usize * 6 + slot]
    }

    pub(super) fn is_skipping(&self, state: u32) -> bool {
        self.slot(state, 0) & 1 != 0
    }

    pub(super) fn is_accepting(&self, state: u32) -> bool {
        self.slot(state, 0) & 2 != 0
    }

    fn actions_at(&self, state: u32) -> usize {
        self.slot(state, 1) as usize
    }

    pub(super) fn tokenizer_mask(&self, state: u32) -> u32 {
        self.slot(state, 3)
    }

    /// What to do in this state, whatever comes next.
    pub(super) fn default_reduce(&self, state: u32) -> Option<Action> {
        Some(Action(self.slot(state, 4))).filter(|action| action.0 != 0)
    }

    pub(super) fn forced_reduce(&self, state: u32) -> Action {
        Action(self.slot(state, 5))
    }

    pub(super) fn has_no_actions(&self, state: u32) -> bool {
        self.data[self.actions_at(state)] == END && self.default_reduce(state).is_none()
    }

    fn pair(&self, at: usize) -> u32 {
        u32::from(self.data[at]) | u32::from(self.data[at + 1]) << 16
    }

    /// The state after `term` in `state`. `loose` takes the usual one if there is none for this state.
    pub(super) fn goto(&self, state: u32, term: u16, loose: bool) -> Option<u32> {
        let table = &self.goto;
        if term >= table[0] {
            return None;
        }
        let mut at = usize::from(table[usize::from(term) + 1]);
        loop {
            let (tag, target) = (table[at], u32::from(table[at + 1]));
            let is_last = tag & 1 != 0;
            if is_last && loose {
                return Some(target);
            }
            let end = at + 2 + usize::from(tag >> 1);
            if table[at + 2..end]
                .iter()
                .any(|from| u32::from(*from) == state)
            {
                return Some(target);
            }
            if is_last {
                return None;
            }
            at = end;
        }
    }

    /// The actions of a state for tokens, and then for what may stand between them. `wanted` gets the term, or
    /// none for the action that stands for all other terms.
    pub(super) fn each_action(
        &self,
        state: u32,
        mut wanted: impl FnMut(Option<u16>, Action) -> bool,
    ) {
        for slot in [1, 2] {
            let mut at = self.slot(state, slot) as usize;
            loop {
                if self.data[at] == END {
                    match self.data[at + 1] {
                        NEXT => at = self.pair(at + 2) as usize,
                        OTHER => {
                            if !wanted(None, Action(self.pair(at + 2))) {
                                return;
                            }
                            break;
                        }
                        _ => break,
                    }
                }
                if !wanted(Some(self.data[at]), Action(self.pair(at + 1))) {
                    return;
                }
                at += 3;
            }
        }
    }

    pub(super) fn action_for(&self, state: u32, term: u16) -> Option<Action> {
        let mut found = None;
        self.each_action(state, |known, action| {
            if known.is_none_or(|known| known == term || known == ERROR) {
                found = Some(action);
            }
            found.is_none()
        });
        found.filter(|action| action.0 != 0)
    }

    /// The action that needs no token, if there is one, and those for tokens.
    pub(super) fn actions(&self, state: u32) -> impl Iterator<Item = Action> {
        let for_tokens = self.token_actions(state).map(|(_, action)| action);
        self.default_reduce(state).into_iter().chain(for_tokens)
    }

    fn token_actions(&self, state: u32) -> impl Iterator<Item = (u16, Action)> {
        let mut at = self.actions_at(state);
        std::iter::from_fn(move || {
            if self.data[at] == END {
                if self.data[at + 1] != NEXT {
                    return None;
                }
                at = self.pair(at + 2) as usize;
            }
            at += 3;
            Some((self.data[at - 3], Action(self.pair(at - 2))))
        })
    }

    /// The states that can follow by a token or by going to them, each with the first term that leads there.
    pub(super) fn next_states(&self, state: u32) -> Vec<(u16, u32)> {
        let mut next: Vec<(u16, u32)> = Vec::new();
        for (term, action) in self
            .token_actions(state)
            .filter(|(_, action)| !action.is_reduce())
        {
            let target = u32::from(action.value());
            if next.iter().all(|(_, known)| *known != target) {
                next.push((term, target));
            }
        }
        next
    }
}
