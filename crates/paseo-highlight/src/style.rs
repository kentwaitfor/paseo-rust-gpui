use std::fmt;

/// What a piece of code is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Keyword,
    Comment,
    String,
    Number,
    Literal,
    Function,
    Definition,
    Class,
    Type,
    Tag,
    Attribute,
    Property,
    Variable,
    Operator,
    Punctuation,
    Regexp,
    Escape,
    Meta,
    Heading,
    Link,
    DiffAddition,
    DiffDeletion,
}

impl Style {
    pub const ALL: [Self; 22] = [
        Self::Keyword,
        Self::Comment,
        Self::String,
        Self::Number,
        Self::Literal,
        Self::Function,
        Self::Definition,
        Self::Class,
        Self::Type,
        Self::Tag,
        Self::Attribute,
        Self::Property,
        Self::Variable,
        Self::Operator,
        Self::Punctuation,
        Self::Regexp,
        Self::Escape,
        Self::Meta,
        Self::Heading,
        Self::Link,
        Self::DiffAddition,
        Self::DiffDeletion,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }

    /// The name that Paseo's messages use.
    pub fn name(self) -> &'static str {
        match self {
            Self::Keyword => "keyword",
            Self::Comment => "comment",
            Self::String => "string",
            Self::Number => "number",
            Self::Literal => "literal",
            Self::Function => "function",
            Self::Definition => "definition",
            Self::Class => "class",
            Self::Type => "type",
            Self::Tag => "tag",
            Self::Attribute => "attribute",
            Self::Property => "property",
            Self::Variable => "variable",
            Self::Operator => "operator",
            Self::Punctuation => "punctuation",
            Self::Regexp => "regexp",
            Self::Escape => "escape",
            Self::Meta => "meta",
            Self::Heading => "heading",
            Self::Link => "link",
            Self::DiffAddition => "diffAddition",
            Self::DiffDeletion => "diffDeletion",
        }
    }
}

/// The styles of one piece of code, the outermost first. There is nearly always one, but the mark of a
/// markdown heading is a heading and meta at once. [`Display`](fmt::Display) writes `heading meta`, as in
/// Paseo's messages.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Styles {
    first: Style,
    more: Vec<Style>,
}

impl Styles {
    pub fn iter(&self) -> impl Iterator<Item = Style> {
        std::iter::once(self.first).chain(self.more.iter().copied())
    }

    /// The style, if there is just one. Paseo's app gives a color only to these.
    pub fn single(&self) -> Option<Style> {
        self.more.is_empty().then_some(self.first)
    }

    /// The same styles with one more inside them.
    pub fn with(mut self, inner: Style) -> Self {
        self.more.push(inner);
        self
    }
}

impl From<Style> for Styles {
    fn from(first: Style) -> Self {
        Self {
            first,
            more: Vec::new(),
        }
    }
}

impl fmt::Display for Styles {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.first.name())?;
        self.more
            .iter()
            .try_for_each(|style| write!(f, " {}", style.name()))
    }
}
