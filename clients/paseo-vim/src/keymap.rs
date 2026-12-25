//! What keys mean, before anybody maps them to something else.

use std::rc::Rc;

use crate::editor::Direction;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    ToTopLine,
    ToMiddleLine,
    ToBottomLine,
    ByLetters,
    ByLines,
    ByRows,
    ByWords,
    ByParagraph,
    BySentence,
    ByPage,
    ByHalfPage,
    ToLineOrEdge,
    ToRowEnd,
    ToRowStart,
    ToLineStart,
    ToFirstLetter,
    ToLineEnd,
    ToMatchingBracket,
    ToLetter,
    TillLetter,
    RepeatLetterSearch,
    ToMark,
    JumpToMark,
    ToSymbol,
    ToColumn,
    ToOtherEnd,
    ToMatch,
    SelectMatch,
    TextObject,
    /// All lines from the one of the caret on.
    OverLines,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MotionArgs {
    pub forward: bool,
    pub linewise: bool,
    pub inclusive: bool,
    pub to_jump_list: bool,
    pub word_end: bool,
    pub big_word: bool,
    /// Without a number it means something else than with one.
    pub explicit_repeat: bool,
    pub to_first_letter: bool,
    pub same_line: bool,
    pub inner: bool,
    pub repeat_offset: i64,
    pub repeat: i64,
    pub repeat_is_explicit: bool,
    pub letter: Option<char>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    Delete,
    Yank,
    Change,
    IndentAnew,
    Indent(Direction),
    ToggleCase,
    ToLower,
    ToUpper,
    HardWrap,
    Rot13,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OperatorArgs {
    pub linewise: bool,
    pub full_line: bool,
    pub keeps_caret: bool,
    pub moves_caret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertAt {
    AfterLetter,
    LineEnd,
    LineStart,
    FirstLetter,
    StartOfSelected,
    EndOfSelected,
    Here,
    LastEdit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Top,
    Center,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Letters,
    Lines,
    Block,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    WalkJumpList(Direction),
    Scroll(Direction),
    ScrollToCaret(Position),
    ReplayMacro,
    RecordMacro,
    ToggleOverwrite,
    Insert(InsertAt),
    Overwrite,
    NewLine(Direction),
    ToggleVisual(Shape),
    Reselect,
    JoinLines { keeps_spaces: bool },
    Paste { after: bool, matches_indent: bool },
    Undo,
    Redo,
    SetRegister,
    InsertRegister,
    OneNormalCommand,
    SetMark,
    Replace,
    Increment { increases: bool },
    RepeatLastEdit,
    IndentLine(Direction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// It is asked for.
    Prompt,
    Word {
        whole: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    Keys(String),
    Move(Motion, MotionArgs),
    Operate(Operator, OperatorArgs),
    /// `lines` makes it act on whole lines if something is selected.
    OperateOver {
        operator: Operator,
        args: OperatorArgs,
        motion: Motion,
        motion_args: MotionArgs,
        lines: bool,
    },
    Act {
        action: Action,
        /// Goes there before.
        motion: Option<Motion>,
    },
    Search {
        forward: bool,
        query: Query,
    },
    Ex,
    Nothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Normal,
    Visual,
    Insert,
    /// After an operator.
    Pending,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub keys: String,
    /// `None` for all but inserting.
    pub context: Option<Context>,
    pub deed: Deed,
    /// `.` does it again.
    pub is_edit: bool,
    /// What is inserted is repeated along with it.
    pub interlaces: bool,
    pub leaves_block: bool,
    /// The keys it stands for do not mean what a person mapped them to.
    pub is_plain: bool,
}

impl Command {
    pub fn new(keys: &str, deed: Deed) -> Self {
        Self {
            keys: keys.to_owned(),
            context: None,
            deed,
            is_edit: false,
            interlaces: false,
            leaves_block: false,
            is_plain: true,
        }
    }

    pub fn within(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    const fn edits(mut self) -> Self {
        self.is_edit = true;
        self
    }
}

macro_rules! args {
    ($kind:ident $(, $name:ident)*) => {
        $kind { $($name: true,)* ..$kind::default() }
    };
}

fn to_keys(keys: &str, to: &str) -> Command {
    Command::new(keys, Deed::Keys(to.to_owned()))
}

fn moves(keys: &str, motion: Motion, args: MotionArgs) -> Command {
    Command::new(keys, Deed::Move(motion, args))
}

fn operates(keys: &str, operator: Operator, args: OperatorArgs) -> Command {
    Command::new(keys, Deed::Operate(operator, args))
}

fn over(keys: &str, operator: Operator, motion: Motion, motion_args: MotionArgs) -> Command {
    Command::new(
        keys,
        Deed::OperateOver {
            operator,
            args: OperatorArgs::default(),
            motion,
            motion_args,
            lines: false,
        },
    )
}

fn acts(keys: &str, action: Action) -> Command {
    let motion = None;
    Command::new(keys, Deed::Act { action, motion })
}

fn goes_and_acts(keys: &str, motion: Motion, action: Action) -> Command {
    let motion = Some(motion);
    Command::new(keys, Deed::Act { action, motion })
}

fn searches(keys: &str, forward: bool, query: Query) -> Command {
    Command::new(keys, Deed::Search { forward, query })
}

/// In the order in which they are looked for.
pub fn defaults() -> Vec<Rc<Command>> {
    let all = [named_keys(), motions(), operators(), actions(), others()];
    all.into_iter().flatten().map(Rc::new).collect()
}

fn named_keys() -> Vec<Command> {
    use Context::{Insert, Normal, Visual};
    vec![
        to_keys("<Left>", "h"),
        to_keys("<Right>", "l"),
        to_keys("<Up>", "k"),
        to_keys("<Down>", "j"),
        to_keys("g<Up>", "gk"),
        to_keys("g<Down>", "gj"),
        to_keys("<Space>", "l"),
        to_keys("<BS>", "h"),
        to_keys("<Del>", "x"),
        to_keys("<C-Space>", "W"),
        to_keys("<C-BS>", "B"),
        to_keys("<S-Space>", "w"),
        to_keys("<S-BS>", "b"),
        to_keys("<C-n>", "j"),
        to_keys("<C-p>", "k"),
        to_keys("<C-[>", "<Esc>"),
        to_keys("<C-c>", "<Esc>"),
        to_keys("<C-[>", "<Esc>").within(Insert),
        to_keys("<C-c>", "<Esc>").within(Insert),
        to_keys("<C-Esc>", "<Esc>"),
        to_keys("<C-Esc>", "<Esc>").within(Insert),
        to_keys("s", "cl").within(Normal),
        to_keys("s", "c").within(Visual),
        to_keys("S", "cc").within(Normal),
        to_keys("S", "VdO").within(Visual),
        to_keys("<Home>", "0"),
        to_keys("<End>", "$"),
        to_keys("<PageUp>", "<C-b>"),
        to_keys("<PageDown>", "<C-f>"),
        to_keys("<CR>", "j^").within(Normal),
        to_keys("<Ins>", "i").within(Normal),
        acts("<Ins>", Action::ToggleOverwrite).within(Insert),
    ]
}

fn motions() -> Vec<Command> {
    use Motion::*;
    type A = MotionArgs;
    let none = A::default();
    let paste = |after| Action::Paste {
        after,
        matches_indent: true,
    };
    vec![
        moves("H", ToTopLine, args!(A, linewise, to_jump_list)),
        moves("M", ToMiddleLine, args!(A, linewise, to_jump_list)),
        moves("L", ToBottomLine, args!(A, linewise, to_jump_list)),
        moves("h", ByLetters, none),
        moves("l", ByLetters, args!(A, forward)),
        moves("j", ByLines, args!(A, forward, linewise)),
        moves("k", ByLines, args!(A, linewise)),
        moves("gj", ByRows, args!(A, forward)),
        moves("gk", ByRows, none),
        moves("w", ByWords, args!(A, forward)),
        moves("W", ByWords, args!(A, forward, big_word)),
        moves("e", ByWords, args!(A, forward, word_end, inclusive)),
        moves(
            "E",
            ByWords,
            args!(A, forward, word_end, big_word, inclusive),
        ),
        moves("b", ByWords, none),
        moves("B", ByWords, args!(A, big_word)),
        moves("ge", ByWords, args!(A, word_end, inclusive)),
        moves("gE", ByWords, args!(A, word_end, big_word, inclusive)),
        moves("{", ByParagraph, args!(A, to_jump_list)),
        moves("}", ByParagraph, args!(A, forward, to_jump_list)),
        moves("(", BySentence, none),
        moves(")", BySentence, args!(A, forward)),
        moves("<C-f>", ByPage, args!(A, forward)),
        moves("<C-b>", ByPage, none),
        moves("<C-d>", ByHalfPage, args!(A, forward, explicit_repeat)),
        moves("<C-u>", ByHalfPage, args!(A, explicit_repeat)),
        moves(
            "gg",
            ToLineOrEdge,
            args!(A, explicit_repeat, linewise, to_jump_list),
        ),
        moves(
            "G",
            ToLineOrEdge,
            args!(A, forward, explicit_repeat, linewise, to_jump_list),
        ),
        moves("g$", ToRowEnd, none),
        moves("g^", ToRowStart, none),
        moves("g0", ToRowStart, none),
        moves("0", ToLineStart, none),
        moves("^", ToFirstLetter, none),
        moves("+", ByLines, args!(A, forward, to_first_letter)),
        moves("-", ByLines, args!(A, to_first_letter)),
        moves(
            "_",
            ByLines,
            A {
                repeat_offset: -1,
                ..args!(A, forward, to_first_letter)
            },
        ),
        moves("$", ToLineEnd, args!(A, inclusive)),
        moves("%", ToMatchingBracket, args!(A, inclusive, to_jump_list)),
        moves("f<character>", ToLetter, args!(A, forward, inclusive)),
        moves("F<character>", ToLetter, none),
        moves("t<character>", TillLetter, args!(A, forward, inclusive)),
        moves("T<character>", TillLetter, none),
        moves(";", RepeatLetterSearch, args!(A, forward)),
        moves(",", RepeatLetterSearch, none),
        moves("'<register>", ToMark, args!(A, to_jump_list, linewise)),
        moves("`<register>", ToMark, args!(A, to_jump_list)),
        moves("]`", JumpToMark, args!(A, forward)),
        moves("[`", JumpToMark, none),
        moves("]'", JumpToMark, args!(A, forward, linewise)),
        moves("['", JumpToMark, args!(A, linewise)),
        // These come before the more general ones.
        acts("]p", paste(true)).edits(),
        acts("[p", paste(false)).edits(),
        moves("]<character>", ToSymbol, args!(A, forward, to_jump_list)),
        moves("[<character>", ToSymbol, args!(A, to_jump_list)),
        moves("|", ToColumn, none),
        moves("o", ToOtherEnd, none).within(Context::Visual),
        moves("O", ToOtherEnd, args!(A, same_line)).within(Context::Visual),
    ]
}

fn operators() -> Vec<Command> {
    use Context::{Insert, Normal, Visual};
    use Motion::{ByLetters, ByWords, OverLines, ToLineEnd, ToLineStart, ToMatch};
    use Operator::*;
    type A = OperatorArgs;
    type M = MotionArgs;
    let (none, ahead) = (A::default(), args!(M, forward));
    let mut delete_before = over("X", Delete, ByLetters, M::default());
    if let Deed::OperateOver { lines, .. } = &mut delete_before.deed {
        *lines = true;
    }
    let mut toggle = over("~", ToggleCase, ByLetters, ahead);
    if let Deed::OperateOver { args, .. } = &mut toggle.deed {
        args.moves_caret = true;
    }
    let to_match = |keys, args| moves(keys, ToMatch, args);
    let select_match = |keys, args| moves(keys, Motion::SelectMatch, args);
    vec![
        operates("d", Delete, none),
        operates("y", Yank, none),
        operates("c", Change, none),
        operates("=", IndentAnew, none),
        operates(">", Indent(Direction::Ahead), none),
        operates("<", Indent(Direction::Back), none),
        operates("g~", ToggleCase, none),
        operates("gu", ToLower, none).edits(),
        operates("gU", ToUpper, none).edits(),
        to_match("n", args!(M, forward, to_jump_list)),
        to_match("N", args!(M, to_jump_list)),
        select_match("gn", ahead),
        select_match("gN", M::default()),
        operates("gq", HardWrap, none),
        operates("gw", HardWrap, args!(A, keeps_caret)),
        operates("g?", Rot13, none),
        over("x", Delete, ByLetters, ahead),
        delete_before,
        over("D", Delete, ToLineEnd, args!(M, inclusive)).within(Normal),
        operates("D", Delete, args!(A, linewise)).within(Visual),
        over("Y", Yank, OverLines, args!(M, linewise)).within(Normal),
        operates("Y", Yank, args!(A, linewise)).within(Visual),
        over("C", Change, ToLineEnd, args!(M, inclusive)).within(Normal),
        operates("C", Change, args!(A, linewise)).within(Visual),
        toggle.within(Normal),
        operates("~", ToggleCase, none).within(Visual),
        over("<C-u>", Delete, ToLineStart, M::default()).within(Insert),
        over("<C-w>", Delete, ByWords, M::default()).within(Insert),
        Command::new("<C-w>", Deed::Nothing).within(Normal),
    ]
}

fn actions() -> Vec<Command> {
    use Context::{Insert, Normal, Visual};
    use Direction::{Ahead, Back};
    use InsertAt::*;
    use Motion::ToFirstLetter;
    let insert = |keys, at| acts(keys, Action::Insert(at)).edits();
    let scroll = |position| Action::ScrollToCaret(position);
    let paste = |after| Action::Paste {
        after,
        matches_indent: false,
    };
    let join = |keeps_spaces| Action::JoinLines { keeps_spaces };
    let increment = |increases| Action::Increment { increases };
    let mut new_lines = [("o", Ahead), ("O", Back)].map(|(keys, direction)| {
        let command = acts(keys, Action::NewLine(direction)).edits();
        command.within(Normal)
    });
    for command in &mut new_lines {
        command.interlaces = true;
    }
    let [below, above] = new_lines;
    let mut change_lines = operates(
        "R",
        Operator::Change,
        args!(OperatorArgs, linewise, full_line),
    );
    change_lines.leaves_block = true;
    let case = |keys, operator| operates(keys, operator, OperatorArgs::default()).edits();
    vec![
        acts("<C-i>", Action::WalkJumpList(Ahead)),
        acts("<C-o>", Action::WalkJumpList(Back)),
        acts("<C-e>", Action::Scroll(Ahead)),
        acts("<C-y>", Action::Scroll(Back)),
        insert("a", AfterLetter).within(Normal),
        insert("A", LineEnd).within(Normal),
        insert("A", EndOfSelected).within(Visual),
        insert("i", Here).within(Normal),
        insert("gi", LastEdit).within(Normal),
        insert("I", FirstLetter).within(Normal),
        insert("gI", LineStart).within(Normal),
        insert("I", StartOfSelected).within(Visual),
        below,
        above,
        acts("v", Action::ToggleVisual(Shape::Letters)),
        acts("V", Action::ToggleVisual(Shape::Lines)),
        acts("<C-v>", Action::ToggleVisual(Shape::Block)),
        acts("<C-q>", Action::ToggleVisual(Shape::Block)),
        acts("gv", Action::Reselect),
        acts("J", join(false)).edits(),
        acts("gJ", join(true)).edits(),
        acts("p", paste(true)).edits(),
        acts("P", paste(false)).edits(),
        acts("r<character>", Action::Replace).edits(),
        acts("@<register>", Action::ReplayMacro),
        acts("q<register>", Action::RecordMacro),
        acts("R", Action::Overwrite).edits().within(Normal),
        change_lines.within(Visual),
        acts("u", Action::Undo).within(Normal),
        case("u", Operator::ToLower).within(Visual),
        case("U", Operator::ToUpper).within(Visual),
        acts("<C-r>", Action::Redo),
        acts("m<register>", Action::SetMark),
        acts("\"<register>", Action::SetRegister),
        acts("<C-r><register>", Action::InsertRegister)
            .edits()
            .within(Insert),
        acts("<C-o>", Action::OneNormalCommand).within(Insert),
        acts("zz", scroll(Position::Center)),
        goes_and_acts("z.", ToFirstLetter, scroll(Position::Center)),
        acts("zt", scroll(Position::Top)),
        goes_and_acts("z<CR>", ToFirstLetter, scroll(Position::Top)),
        acts("zb", scroll(Position::Bottom)),
        goes_and_acts("z-", ToFirstLetter, scroll(Position::Bottom)),
        acts(".", Action::RepeatLastEdit),
        acts("<C-a>", increment(true)).edits(),
        acts("<C-x>", increment(false)).edits(),
        acts("<C-t>", Action::IndentLine(Ahead)).within(Insert),
        acts("<C-d>", Action::IndentLine(Back)).within(Insert),
    ]
}

fn others() -> Vec<Command> {
    let object = |keys, args| moves(keys, Motion::TextObject, args);
    let word = |whole| Query::Word { whole };
    vec![
        object("a<register>", MotionArgs::default()),
        object("i<register>", args!(MotionArgs, inner)),
        searches("/", true, Query::Prompt),
        searches("?", false, Query::Prompt),
        searches("*", true, word(true)),
        searches("#", false, word(true)),
        searches("g*", true, word(false)),
        searches("g#", false, word(false)),
        Command::new(":", Deed::Ex),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Full,
    Partial,
}

const LETTER: &str = "<character>";
const REGISTER: &str = "<register>";

/// The last key can be any letter.
pub fn takes_letter(keys: &str) -> bool {
    keys.ends_with(LETTER)
}

pub fn takes_any(keys: &str) -> bool {
    takes_letter(keys) || keys.ends_with(REGISTER)
}

/// How far what was pressed fits to keys that mean something.
pub fn fit(pressed: &str, keys: &str) -> Option<Fit> {
    let any = keys.strip_suffix(LETTER).or(keys.strip_suffix(REGISTER));
    let is_full = match any {
        Some(before) => pressed.len() > before.len() && pressed.starts_with(before),
        None => pressed == keys,
    };
    let is_partial = || any.unwrap_or(keys).starts_with(pressed);
    if is_full {
        Some(Fit::Full)
    } else {
        is_partial().then_some(Fit::Partial)
    }
}
