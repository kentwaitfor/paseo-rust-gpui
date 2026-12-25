use std::cmp::Reverse;
use std::ops::Range;
use std::rc::Rc;

use super::grammar::{Action, END, ERROR, External, Grammar, Specializer, Tokenizer};
use super::input::{Input, Token};
use super::stack::{MARGIN, Stack, View};
use super::tree::Tree;

/// After a mistake, how many steps may follow several stacks before only the best one is left.
const RECOVER_DISTANCE: usize = 5;
const MAX_REMAINING_PER_STEP: usize = 3;
const MAX_STACKS: usize = 12;
const FORCE_REDUCE_LIMIT: usize = 10;
/// Stacks with more records than this have gone on side by side for too long.
const MANY_RECORDS: usize = 125;
const MAX_BIG_REDUCTIONS: usize = 300;
const CUT_DEPTH: usize = 2800;
const CUT_TO: usize = 2000;

type Stacks<C> = Vec<Stack<C>>;

/// Long reductions from the same start, as in a very long sum. They make a tree too deep to walk.
#[derive(Default)]
pub(super) struct BigReductions {
    start: Option<usize>,
    size: usize,
    count: usize,
}

impl BigReductions {
    pub fn add(&mut self, start: usize, size: usize) {
        if self.start == Some(start) {
            self.count += 1;
            self.size = size;
        } else if self.size < size {
            *self = Self {
                start: Some(start),
                size,
                count: 1,
            };
        }
    }
}

/// What all stacks of a parse use.
pub(super) struct Shared<C: 'static> {
    pub grammar: &'static Grammar<C>,
    pub input: Input,
    pub big_reductions: BigReductions,
}

#[derive(Clone, Copy)]
struct Choice {
    action: Action,
    term: u16,
    end: usize,
}

/// Reads one text with one grammar, a step at a time.
pub struct Parse<C: 'static> {
    shared: Shared<C>,
    /// What each tokenizer found last, since several stacks can ask for the same place.
    tokens: Vec<Token>,
    main: Option<Token>,
    choices: Vec<Choice>,
    stacks: Stacks<C>,
    first_pos: usize,
    recovering: usize,
    stop_at: Option<usize>,
}

/// A stack that could not go on, and the token it stopped at.
struct Stopped<C> {
    stack: Stack<C>,
    term: u16,
    end: usize,
}

impl<C: Clone> Parse<C> {
    /// `ranges` are the parts of `text` to read.
    pub fn new(grammar: &'static Grammar<C>, text: Rc<[u16]>, ranges: Vec<Range<usize>>) -> Self {
        let input = Input::new(text, ranges);
        Self {
            tokens: vec![
                Token {
                    start: usize::MAX,
                    ..Token::default()
                };
                grammar.spec.tokenizers.len()
            ],
            main: None,
            choices: Vec::new(),
            stacks: vec![Stack::start(grammar, input.pos)],
            // Lezer counts from zero here too, which only means that the first steps do nothing.
            first_pos: 0,
            recovering: 0,
            stop_at: None,
            shared: Shared {
                grammar,
                input,
                big_reductions: BigReductions::default(),
            },
        }
    }

    /// Reads only as far as this place and a little more.
    pub fn stop_at(&mut self, pos: usize) {
        self.stop_at = Some(pos);
    }

    /// Moves every stack that is the furthest behind by one token. Returns the tree at the end.
    pub fn advance(&mut self) -> Option<Tree> {
        let pos = self.first_pos;
        let mut stacks = std::mem::take(&mut self.stacks);
        let mut moved: Stacks<C> = Vec::new();
        let mut stopped: Vec<Stopped<C>> = Vec::new();

        let big = &self.shared.big_reductions;
        if big.count > MAX_BIG_REDUCTIONS
            && let [stack] = stacks.as_mut_slice()
        {
            // These can be big reductions too, so the start can move while they go on.
            while stack.force_reduce(&mut self.shared)
                && stack.top_start() >= self.shared.big_reductions.start
                && stack.top_start().is_some()
            {}
            self.shared.big_reductions.count = 0;
            self.shared.big_reductions.size = 0;
        }

        let mut split = Vec::new();
        stacks.reverse();
        while let Some(mut stack) = stacks.pop() {
            loop {
                self.main = None;
                if stack.pos > pos {
                    moved.push(stack);
                } else if self.advance_stack(&mut stack, Some((&mut moved, &mut split))) {
                    continue;
                } else {
                    let token = self.main_token(&stack);
                    stopped.push(Stopped {
                        stack,
                        term: token.value.unwrap_or(ERROR),
                        end: token.end,
                    });
                }
                break;
            }
            // Stacks that split off take their turn after the ones that wait.
            if !split.is_empty() {
                split.reverse();
                split.append(&mut stacks);
                std::mem::swap(&mut stacks, &mut split);
            }
        }

        if moved.is_empty() {
            if let Some(finished) = self.finished(&stopped) {
                return Some(self.tree(&stopped[finished].stack));
            }
            if self.recovering == 0 {
                self.recovering = RECOVER_DISTANCE;
            }
        }
        if self.recovering > 0 && !stopped.is_empty() {
            let finished = if self.stop_at.is_some_and(|end| stopped[0].stack.pos > end) {
                Some(stopped.swap_remove(0).stack)
            } else {
                self.recover(stopped, &mut moved)
            };
            if let Some(mut stack) = finished {
                stack.force_all(&mut self.shared);
                return Some(self.tree(&stack));
            }
        }
        if self.recovering > 0 {
            let most = if self.recovering == 1 {
                1
            } else {
                self.recovering * MAX_REMAINING_PER_STEP
            };
            if moved.len() > most {
                moved.sort_by_key(|stack| Reverse(stack.score));
                moved.truncate(most);
            }
            if moved.iter().any(|stack| stack.reduce_pos > pos) {
                self.recovering -= 1;
            }
        } else if moved.len() > 1 {
            prune(&mut moved);
        }
        if moved.is_empty() {
            // Lezer fails here. No grammar gets to this.
            return Some(Tree::build(&[], self.shared.grammar, 0, pos));
        }
        self.first_pos = moved.iter().map(|stack| stack.pos).min().unwrap_or(pos);
        self.stacks = moved;
        None
    }

    fn tree(&self, stack: &Stack<C>) -> Tree {
        let start = self.shared.input.ranges[0].start;
        Tree::build(
            &stack.records.collect(),
            self.shared.grammar,
            start,
            stack.pos,
        )
    }

    /// The best of the stacks that read everything.
    fn finished(&self, stopped: &[Stopped<C>]) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (index, Stopped { stack, .. }) in stopped.iter().enumerate() {
            let is_at_end = stack.pos == self.shared.input.end
                || self.stop_at.is_some_and(|end| stack.pos > end);
            if is_at_end
                && self.shared.grammar.is_accepting(stack.state)
                && best.is_none_or(|best| stopped[best].stack.score < stack.score)
            {
                best = Some(index);
            }
        }
        best
    }

    /// Takes the next step of a stack. If there are several, `others` gets the stacks that split off: first the
    /// ones that moved, then the ones that did not. False if there is no step to take.
    fn advance_stack(
        &mut self,
        stack: &mut Stack<C>,
        mut others: Option<(&mut Stacks<C>, &mut Stacks<C>)>,
    ) -> bool {
        let start = stack.pos;
        if self.stop_at.is_some_and(|end| start > end) {
            return stack.force_reduce(&mut self.shared);
        }
        if let Some(reduce) = self.shared.grammar.default_reduce(stack.state) {
            stack.reduce(&mut self.shared, reduce);
            return true;
        }
        if stack.depth() >= CUT_DEPTH {
            while stack.depth() > CUT_TO && stack.force_reduce(&mut self.shared) {}
        }
        self.find_choices(stack);
        let choices = std::mem::take(&mut self.choices);
        let count = if others.is_some() {
            choices.len()
        } else {
            choices.len().min(1)
        };
        for (index, choice) in choices[..count].iter().enumerate() {
            let is_last = index + 1 == count;
            let mut apply = |stack: &mut Stack<C>| {
                let from = self.main.map_or(stack.pos, |main| main.start);
                stack.apply(
                    &mut self.shared,
                    choice.action,
                    choice.term,
                    from,
                    choice.end,
                );
            };
            if is_last {
                apply(stack);
            } else if let Some((moved, split)) = &mut others {
                let mut other = stack.split();
                apply(&mut other);
                if other.pos > start {
                    moved.push(other)
                } else {
                    split.push(other)
                }
            }
        }
        self.choices = choices;
        count > 0
    }

    fn find_choices(&mut self, stack: &mut Stack<C>) {
        let grammar = self.shared.grammar;
        self.choices.clear();
        let mask = grammar.tokenizer_mask(stack.state);
        let context = stack.context_hash();
        let mut look_ahead = 0;
        let mut main = None;
        for (index, tokenizer) in grammar.spec.tokenizers.iter().enumerate() {
            let flags = match tokenizer {
                Tokenizer::External(External {
                    contextual,
                    fallback,
                    extend,
                    ..
                }) => (*contextual, *fallback, *extend),
                _ => (false, false, false),
            };
            let (contextual, fallback, extend) = flags;
            if mask & 1 << index == 0 || main.is_some() && !fallback {
                continue;
            }
            let known = &self.tokens[index];
            if contextual
                || known.start != stack.pos
                || known.mask != mask
                || known.context != context
            {
                self.shared.input.token = *known;
                self.read_token(index, tokenizer, stack);
                self.tokens[index] = Token {
                    mask,
                    context,
                    ..self.shared.input.token
                };
            }
            let token = self.tokens[index];
            if token.look_ahead > token.end + MARGIN {
                look_ahead = look_ahead.max(token.look_ahead);
            }
            let value = token.value.unwrap_or(ERROR);
            if value != ERROR {
                let before = self.choices.len();
                if let Some(extended) = token.extended {
                    self.add_choices(stack, extended, token.end);
                }
                self.add_choices(stack, value, token.end);
                if !extend {
                    main = Some(token);
                    if self.choices.len() > before {
                        break;
                    }
                }
            }
        }
        if look_ahead > 0 {
            stack.set_look_ahead(look_ahead);
        }
        if main.is_none() && stack.pos == self.shared.input.end {
            let value = grammar.end_of_file();
            main = Some(Token {
                start: stack.pos,
                end: stack.pos,
                value: Some(value),
                ..Token::default()
            });
            self.add_choices(stack, value, stack.pos);
        }
        self.main = main;
    }

    fn add_choices(&mut self, stack: &Stack<C>, term: u16, end: usize) {
        let choices = &mut self.choices;
        self.shared
            .grammar
            .each_action(stack.state, |known, action| {
                let fits = known.map_or(choices.is_empty(), |known| known == term);
                if fits && choices.iter().all(|choice| choice.action != action) {
                    choices.push(Choice { action, term, end });
                }
                true
            });
    }

    fn main_token(&self, stack: &Stack<C>) -> Token {
        let input = &self.shared.input;
        self.main.unwrap_or_else(|| {
            let value = if stack.pos == input.end {
                self.shared.grammar.end_of_file()
            } else {
                ERROR
            };
            Token {
                start: stack.pos,
                end: input.end.min(stack.pos + 1),
                value: Some(value),
                ..Token::default()
            }
        })
    }

    /// Reads a token into the input's own one.
    fn read_token(&mut self, index: usize, tokenizer: &Tokenizer<C>, stack: &Stack<C>) {
        let Shared { grammar, input, .. } = &mut self.shared;
        let grammar = *grammar;
        let start = input.clip(stack.pos);
        input.start_token(start);
        let view = View { stack, grammar };
        match tokenizer {
            Tokenizer::Group(group) => {
                let precedence = Precedence {
                    table: &grammar.data,
                    at: grammar.spec.token_precedence.into(),
                };
                run_table(&grammar.tokens, input, grammar, *group, precedence);
            }
            Tokenizer::Local {
                precedence,
                otherwise,
                ..
            } => {
                let table = &grammar.local_tokens[index];
                read_local(
                    table,
                    input,
                    grammar,
                    Precedence {
                        table,
                        at: (*precedence).into(),
                    },
                    *otherwise,
                );
            }
            Tokenizer::External(external) => (external.read)(input, &view),
        }
        let token = input.token;
        let Some(value) = token.value else {
            input.token.value = Some(ERROR);
            input.token.end = input.clip(start + 1);
            return;
        };
        let mut text = None;
        for (_, specializer) in grammar
            .spec
            .specializers
            .iter()
            .filter(|(term, _)| *term == value)
        {
            let text = text.get_or_insert_with(|| input.read(token.start, token.end));
            let found = match specializer {
                Specializer::Words(words) => {
                    let word = words.binary_search_by(|(word, _)| (*word).cmp(text.as_str()));
                    word.ok()
                        .map(|index| ((words[index].1 >> 1) as u16, words[index].1 & 1 != 0))
                }
                Specializer::External { find, extend } => {
                    find(text, &view).map(|term| (term, *extend))
                }
            };
            if let Some((term, extend)) = found.filter(|(term, _)| grammar.allows(*term)) {
                if extend {
                    input.token.extended = Some(term);
                } else {
                    input.token.value = Some(term);
                }
                break;
            }
        }
    }

    /// Moves a stack to a later place, if it can go there.
    fn advance_fully(
        &mut self,
        mut stack: Stack<C>,
        moved: &mut Stacks<C>,
    ) -> Result<(), Stack<C>> {
        let pos = stack.pos;
        loop {
            if !self.advance_stack(&mut stack, None) {
                return Err(stack);
            }
            if stack.pos > pos {
                add_unless_known(stack, moved);
                return Ok(());
            }
        }
    }

    /// Tries to get past a mistake in several ways. Returns a stack only at the end of the code.
    fn recover(&mut self, stopped: Vec<Stopped<C>>, moved: &mut Stacks<C>) -> Option<Stack<C>> {
        let mut finished: Option<Stack<C>> = None;
        let mut has_restarted = false;
        for Stopped {
            mut stack,
            mut term,
            mut end,
        } in stopped
        {
            if stack.is_dead_end(self.shared.grammar) {
                if has_restarted {
                    continue;
                }
                has_restarted = true;
                stack.restart();
                match self.advance_fully(stack, moved) {
                    Ok(()) => continue,
                    Err(stuck) => stack = stuck,
                }
            }

            // Finish what is open.
            let mut forced = Some(stack.split());
            let mut last_score = stack.score;
            for _ in 0..FORCE_REDUCE_LIMIT {
                let Some(mut force) = forced.take() else {
                    break;
                };
                if !force.force_reduce(&mut self.shared) {
                    forced = Some(force);
                    break;
                }
                last_score = force.score;
                forced = self.advance_fully(force, moved).err();
            }

            // Act as if something were there.
            for insert in stack.recover_by_insert(&mut self.shared, term) {
                let _ = self.advance_fully(insert, moved);
            }

            // Leave the token out.
            if self.shared.input.end > stack.pos {
                if end == stack.pos {
                    end += 1;
                    term = ERROR;
                }
                stack.recover_by_delete(self.shared.grammar, term, end);
                add_unless_known(stack, moved);
            } else if finished
                .as_ref()
                .is_none_or(|finished| finished.score < last_score)
            {
                finished = forced.or(finished);
            }
        }
        finished
    }
}

fn add_unless_known<C: Clone>(stack: Stack<C>, moved: &mut Stacks<C>) {
    match moved
        .iter_mut()
        .find(|other| other.pos == stack.pos && other.is_same_state(&stack))
    {
        Some(other) if other.score < stack.score => *other = stack,
        Some(_) => {}
        None => moved.push(stack),
    }
}

/// Drops stacks that are in the same state as a better one, or that have gone on side by side for long.
fn prune<C: Clone>(stacks: &mut Stacks<C>) {
    let mut one = 0;
    'next: while one + 1 < stacks.len() {
        let mut two = one + 1;
        while two < stacks.len() {
            let (stack, other) = (&stacks[one], &stacks[two]);
            if stack.is_same_state(other)
                || stack.own_records() > MANY_RECORDS && other.own_records() > MANY_RECORDS
            {
                if (stack.score, stack.own_records()) > (other.score, other.own_records()) {
                    stacks.remove(two);
                    continue;
                }
                stacks.remove(one);
                continue 'next;
            }
            two += 1;
        }
        one += 1;
    }
    if stacks.len() > MAX_STACKS {
        stacks.sort_by_key(|stack| Reverse(stack.score));
        stacks.truncate(MAX_STACKS);
    }
}

/// Which of two tokens for the same text wins: the one that comes first in a list.
#[derive(Clone, Copy)]
struct Precedence<'a> {
    table: &'a [u16],
    at: usize,
}

impl Precedence<'_> {
    fn place(&self, term: u16) -> Option<usize> {
        let list = self.table[self.at..]
            .iter()
            .take_while(|known| **known != END);
        list.into_iter().position(|known| *known == term)
    }

    fn prefers(&self, term: u16, over: u16) -> bool {
        self.place(over)
            .is_none_or(|over| self.place(term).is_none_or(|term| term < over))
    }
}

/// Follows a table of characters for as long as it leads to tokens of the group.
fn run_table<C>(
    table: &[u16],
    input: &mut Input,
    grammar: &Grammar<C>,
    group: u8,
    precedence: Precedence,
) {
    let mask = 1u16 << group;
    let mut state = 0;
    'next: while table[state] & mask != 0 {
        let accepted = usize::from(table[state + 1]);
        for token in table[state + 3..accepted]
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|token| token[1] & mask != 0)
        {
            let term = token[0];
            let wins = input
                .token
                .value
                .is_none_or(|known| known == term || precedence.prefers(term, known));
            if wins && grammar.allows(term) {
                input.accept(term);
                break;
            }
        }
        let count = usize::from(table[state + 2]);
        let edges = &table[accepted..accepted + count * 3];
        if input.next < 0 {
            if count > 0 && edges[count * 3 - 3] == END {
                state = usize::from(edges[count * 3 - 1]);
                continue;
            }
            break;
        }
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = (low + high) / 2;
            let edge = &edges[middle * 3..middle * 3 + 3];
            let to = if edge[1] == 0 {
                0x1_0000
            } else {
                i32::from(edge[1])
            };
            if input.next < i32::from(edge[0]) {
                high = middle;
            } else if input.next >= to {
                low = middle + 1;
            } else {
                state = usize::from(edge[2]);
                input.advance();
                continue 'next;
            }
        }
        break;
    }
}

/// Reads with a table of its own. What the table does not know is one token up to the next that it knows.
fn read_local<C>(
    table: &[u16],
    input: &mut Input,
    grammar: &Grammar<C>,
    precedence: Precedence,
    otherwise: Option<u16>,
) {
    let start = input.pos;
    let mut skipped = 0;
    loop {
        let is_at_end = input.next < 0;
        let next = input.after_next();
        run_table(table, input, grammar, 0, precedence);
        if input.token.value.is_some() {
            break;
        }
        if otherwise.is_none() {
            return;
        }
        if !is_at_end {
            skipped += 1;
        }
        let Some(next) = next else { break };
        input.start_token(next);
    }
    if let Some(otherwise) = otherwise.filter(|_| skipped > 0) {
        input.start_token(start);
        input.accept_at(otherwise, skipped);
    }
}
