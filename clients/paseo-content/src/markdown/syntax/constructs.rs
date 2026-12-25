//! The constructs of markdown: with which character each starts, and what reads it.

use std::rc::Rc;

use super::{
    Extensions, attention, autolink,
    code::Code,
    code_block, code_text, content, definition, document, flow, heading, html_block, html_text,
    label, references, table, text,
    token::Event,
    tokenizer::{Resolver, Shared, Tokenizer},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Construct {
    BlankLine,

    Container,
    List,
    ListContinuation,
    ListIndent,
    ListSpace,
    Quote,
    QuoteContinuation,

    CodeFenced,
    ClosingFence {
        marker: u8,
        size: usize,
    },
    CodeIndented,
    CodeIndentedLine,
    Content,
    ContentLine,
    HeadingAtx,
    HtmlFlow,
    BlankLineAfter,
    /// The next line, if it belongs to the same quotes and lists.
    SameContainerLine,
    SetextUnderline,
    Table,
    ThematicBreak,

    Definition,
    DefinitionTitle,

    Attention,
    Autolink,
    CharacterEscape,
    CharacterReference,
    CodeText,
    HardBreakEscape,
    HtmlText,
    LabelEnd,
    LabelStartImage,
    LabelStartLink,
    LineEnding,
    ReferenceCollapsed,
    ReferenceFull,
    Resource,
}

/// The places where constructs start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Document,
    FlowInitial,
    Flow,
    ContentInitial,
    String,
    Text,
}

impl Field {
    pub fn constructs(self, code: Code) -> &'static [Construct] {
        use Construct::*;
        let c = code.ascii();
        match self {
            Self::Document => match c {
                b'*' | b'+' | b'-' | b'0'..=b'9' => &[List],
                b'>' => &[Quote],
                _ => &[],
            },
            Self::FlowInitial => {
                if code.is_space() {
                    &[CodeIndented]
                } else {
                    &[]
                }
            }
            Self::Flow => match c {
                _ if code.is_end() => &[],
                b'#' => &[HeadingAtx, Table],
                b'*' | b'_' => &[ThematicBreak, Table],
                b'-' => &[SetextUnderline, ThematicBreak, Table],
                b'<' => &[HtmlFlow, Table],
                b'=' => &[SetextUnderline, Table],
                b'`' | b'~' => &[CodeFenced, Table],
                _ => &[Table],
            },
            Self::ContentInitial => match c {
                b'[' => &[Definition],
                _ => &[],
            },
            Self::String => match c {
                b'&' => &[CharacterReference],
                b'\\' => &[CharacterEscape],
                _ => &[],
            },
            Self::Text => match c {
                _ if code.is_line_ending() => &[LineEnding],
                b'!' => &[LabelStartImage],
                b'&' => &[CharacterReference],
                b'*' | b'_' => &[Attention],
                b'<' => &[Autolink, HtmlText],
                b'[' => &[LabelStartLink],
                b'\\' => &[HardBreakEscape, CharacterEscape],
                b']' => &[LabelEnd],
                b'`' => &[CodeText],
                _ => &[],
            },
        }
    }
}

impl Construct {
    /// Parts of other constructs. The tokenizer does not remember them as what it is reading.
    pub fn is_partial(self) -> bool {
        matches!(
            self,
            Self::BlankLine
                | Self::ListIndent
                | Self::ListSpace
                | Self::ClosingFence { .. }
                | Self::CodeIndentedLine
                | Self::ContentLine
                | Self::BlankLineAfter
                | Self::SameContainerLine
                | Self::DefinitionTitle
        )
    }

    /// Whether lines inside it can't start quotes or lists.
    pub fn is_concrete(self) -> bool {
        matches!(self, Self::CodeFenced | Self::HtmlFlow)
    }

    pub fn is_enabled(self, extensions: Extensions) -> bool {
        match self {
            Self::HtmlFlow | Self::HtmlText => extensions.html,
            Self::Table => extensions.tables,
            _ => true,
        }
    }

    pub fn resolver(self) -> Option<Resolver> {
        match self {
            Self::Attention => Some(Resolver::Attention),
            Self::LabelEnd | Self::LabelStartImage | Self::LabelStartLink => Some(Resolver::Label),
            Self::Table => Some(Resolver::Table),
            _ => None,
        }
    }

    pub async fn read(self, t: &Tokenizer, interrupt: bool) -> bool {
        match self {
            Self::BlankLine => flow::blank_line(t).await,

            Self::Container => document::container(t).await,
            Self::List => document::list(t, interrupt).await,
            Self::ListContinuation => document::list_continuation(t).await,
            Self::ListIndent => document::list_indent(t).await,
            Self::ListSpace => document::list_space(t).await,
            Self::Quote => document::quote(t).await,
            Self::QuoteContinuation => document::quote_continuation(t).await,

            Self::CodeFenced => code_block::fenced(t, interrupt).await,
            Self::ClosingFence { marker, size } => code_block::closing_fence(t, marker, size).await,
            Self::CodeIndented => code_block::indented(t).await,
            Self::CodeIndentedLine => code_block::indented_line(t).await,
            Self::Content => content::content(t).await,
            Self::ContentLine => content::line(t).await,
            Self::HeadingAtx => heading::atx(t).await,
            Self::HtmlFlow => html_block::block(t, interrupt).await,
            Self::BlankLineAfter => html_block::blank_line_after(t).await,
            Self::SameContainerLine => flow::same_container_line(t).await,
            Self::SetextUnderline => heading::setext_underline(t, interrupt).await,
            Self::Table => table::table(t).await,
            Self::ThematicBreak => heading::thematic_break(t).await,

            Self::Definition => definition::definition(t).await,
            Self::DefinitionTitle => definition::title(t).await,

            Self::Attention => attention::sequence(t).await,
            Self::Autolink => autolink::autolink(t).await,
            Self::CharacterEscape => references::escape(t).await,
            Self::CharacterReference => references::reference(t).await,
            Self::CodeText => code_text::code(t).await,
            Self::HardBreakEscape => references::hard_break(t).await,
            Self::HtmlText => html_text::tag(t).await,
            Self::LabelEnd => label::end(t).await,
            Self::LabelStartImage => label::start_image(t).await,
            Self::LabelStartLink => label::start_link(t).await,
            Self::LineEnding => text::line_ending(t).await,
            Self::ReferenceCollapsed => label::reference_collapsed(t).await,
            Self::ReferenceFull => label::reference_full(t).await,
            Self::Resource => label::resource(t).await,
        }
    }

    /// Changes the events of a construct that was read, which start at `from`.
    pub fn complete(self, t: &Tokenizer, from: usize) {
        let mut events = t.events.borrow_mut();
        match self {
            Self::CodeText => code_text::resolve(&mut events, from, &t.shared),
            Self::Content => {
                let mut own = events.split_off(from);
                super::inside::resolve(&mut own, &t.shared);
                events.append(&mut own);
            }
            Self::HeadingAtx => heading::resolve_atx(&mut events, from, &t.shared),
            Self::HtmlFlow => html_block::resolve(&mut events, &t.shared),
            Self::LabelEnd => label::resolve_end(&mut events, &t.shared),
            Self::SetextUnderline => heading::resolve_setext(&mut events, &t.shared),
            _ => {}
        }
    }
}

pub fn resolve_all(resolvers: &[Resolver], events: &mut Vec<Event>, shared: &Rc<Shared>) {
    for resolver in resolvers {
        match resolver {
            Resolver::Text => {
                text::join_data(events, shared);
                text::split_line_suffixes(events, shared);
            }
            Resolver::String => text::join_data(events, shared),
            Resolver::Attention => attention::resolve(events, shared),
            Resolver::Label => label::resolve_unused(events, shared),
            Resolver::Table => table::resolve(events, shared),
        }
    }
}
