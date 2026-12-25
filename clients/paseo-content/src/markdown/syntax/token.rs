//! What the tokenizers find: parts of the text, each entered and left again.

use std::rc::Rc;

use super::tokenizer::Tokenizer;

/// A place in the text.
#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    /// Counts the codes of the tokenizer that found it, so it only means something there.
    pub index: usize,
    pub line: usize,
    /// In bytes, from 1.
    pub column: usize,
    /// In bytes from the start of the source.
    pub offset: usize,
}

/// Parts whose inside is left for a tokenizer of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inside {
    Flow,
    Content,
    Text,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chunk(Inside),
    /// Paragraphs and definitions that are not told apart yet.
    Content,
    Data,
    LineEnding,
    LineEndingBlank,
    LinePrefix,
    LineSuffix,
    Whitespace,

    BlockQuote,
    BlockQuoteMarker,
    BlockQuotePrefix,
    BlockQuotePrefixWhitespace,
    ListOrdered,
    ListUnordered,
    ListItem,
    ListItemIndent,
    ListItemMarker,
    ListItemPrefix,
    ListItemPrefixWhitespace,
    ListItemValue,

    AtxHeading,
    AtxHeadingSequence,
    AtxHeadingText,
    CodeFenced,
    CodeFencedFence,
    CodeFencedFenceInfo,
    CodeFencedFenceMeta,
    CodeFencedFenceSequence,
    CodeFlowValue,
    CodeIndented,
    Definition,
    DefinitionDestination,
    DefinitionDestinationLiteral,
    DefinitionDestinationLiteralMarker,
    DefinitionDestinationRaw,
    DefinitionDestinationString,
    DefinitionLabel,
    DefinitionLabelMarker,
    DefinitionLabelString,
    DefinitionMarker,
    DefinitionTitle,
    DefinitionTitleMarker,
    DefinitionTitleString,
    HtmlFlow,
    HtmlFlowData,
    Paragraph,
    SetextHeading,
    SetextHeadingLine,
    SetextHeadingLineSequence,
    SetextHeadingText,
    ThematicBreak,
    ThematicBreakSequence,

    Table,
    TableBody,
    TableCell,
    TableCellDivider,
    TableContent,
    TableDelimiter,
    TableDelimiterFiller,
    TableDelimiterMarker,
    TableDelimiterRow,
    TableHead,
    TableRow,

    AttentionSequence,
    Autolink,
    AutolinkEmail,
    AutolinkMarker,
    AutolinkProtocol,
    CharacterEscape,
    CharacterEscapeMarker,
    CharacterEscapeValue,
    CharacterReference,
    CharacterReferenceMarker,
    CharacterReferenceMarkerHexadecimal,
    CharacterReferenceMarkerNumeric,
    CharacterReferenceValue,
    CodeText,
    CodeTextData,
    CodeTextPadding,
    CodeTextSequence,
    CodeTextSpace,
    Emphasis,
    EmphasisSequence,
    EmphasisText,
    HardBreakEscape,
    HardBreakTrailing,
    HtmlText,
    HtmlTextData,
    Image,
    Label,
    LabelEnd,
    LabelImage,
    LabelImageMarker,
    LabelLink,
    LabelMarker,
    LabelText,
    Link,
    Reference,
    ReferenceMarker,
    ReferenceString,
    Resource,
    ResourceDestination,
    ResourceDestinationLiteral,
    ResourceDestinationLiteralMarker,
    ResourceDestinationRaw,
    ResourceDestinationString,
    ResourceMarker,
    ResourceTitle,
    ResourceTitleMarker,
    ResourceTitleString,
    Strong,
    StrongSequence,
    StrongText,
}

pub struct Token {
    pub kind: Kind,
    pub start: Point,
    /// Only means something once the token was left, see `left`.
    pub end: Point,
    pub left: bool,
    /// The text goes on in another token, such as on the next line of a quote.
    pub next: Option<TokenId>,
    /// The tokenizer that has already read the inside.
    pub tokenizer: Option<Rc<Tokenizer>>,
    /// Quotes and lists.
    pub container: bool,
    /// Whether `*` or `_` may start or end emphasis.
    pub may_open: bool,
    pub may_close: bool,
    /// `[` inside a link, where it can't start another one.
    pub inactive: bool,
    /// `[` or `![` whose `]` was found and starts nothing.
    pub balanced: bool,
}

impl Token {
    pub fn new(kind: Kind, start: Point, end: Point) -> Self {
        Self {
            kind,
            start,
            end,
            left: true,
            next: None,
            tokenizer: None,
            container: false,
            may_open: false,
            may_close: false,
            inactive: false,
            balanced: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TokenId(pub usize);

/// The codes that a tokenizer reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamId(pub usize);

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub enter: bool,
    pub token: TokenId,
    /// Where the places in the token count.
    pub stream: StreamId,
}
