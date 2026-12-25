//! `[label]: address "title"`, and the parts that links have too.

use super::{
    code::Code,
    constructs::Construct,
    token::{Inside, Kind},
    tokenizer::Tokenizer,
};

const LABEL_MAX: usize = 999;

pub async fn definition(t: &Tokenizer) -> bool {
    t.enter(Kind::Definition);
    let start = t.now();
    if !label(t, Label::Definition).await {
        return false;
    }
    let text = t.text_since(start);
    if t.peek().await.ascii() != b':' {
        return false;
    }
    t.mark(Kind::DefinitionMarker);
    whitespace(t).await;
    if !address(t, Address::Definition, usize::MAX).await {
        return false;
    }
    t.attempt(Construct::DefinitionTitle).await;
    t.space(Kind::Whitespace, None).await;
    if !t.peek().await.ends_line() {
        return false;
    }
    t.exit();
    t.shared.define(normalize(&text[1..text.len() - 1]));
    true
}

pub async fn title(t: &Tokenizer) -> bool {
    if !t.peek().await.is_line_ending_or_space() {
        return false;
    }
    whitespace(t).await;
    if !title_string(t, Title::Definition).await {
        return false;
    }
    t.space(Kind::Whitespace, None).await;
    t.peek().await.ends_line()
}

/// The form in which labels are compared.
pub fn normalize(label: &str) -> String {
    let mut joined = String::with_capacity(label.len());
    for part in label
        .split(['\t', '\n', '\r', ' '])
        .filter(|part| !part.is_empty())
    {
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(part);
    }
    joined.to_lowercase().to_uppercase()
}

/// Spaces and line endings, if there are any.
pub async fn whitespace(t: &Tokenizer) {
    let mut kind = Kind::LineSuffix;
    loop {
        let code = t.peek().await;
        if code.is_line_ending() {
            t.mark(Kind::LineEnding);
            kind = Kind::LinePrefix;
        } else if code.is_space() {
            t.space(kind, None).await;
        } else {
            return;
        }
    }
}

#[derive(Clone, Copy)]
pub enum Label {
    Definition,
    Reference,
}

pub async fn label(t: &Tokenizer, of: Label) -> bool {
    let (whole, marker, string) = match of {
        Label::Definition => (
            Kind::DefinitionLabel,
            Kind::DefinitionLabelMarker,
            Kind::DefinitionLabelString,
        ),
        Label::Reference => (
            Kind::Reference,
            Kind::ReferenceMarker,
            Kind::ReferenceString,
        ),
    };
    t.enter(whole);
    t.mark(marker);
    t.peek().await;
    t.enter(string);
    let mut size = 0;
    let mut is_blank = true;
    loop {
        let code = t.peek().await;
        if size > LABEL_MAX
            || code.is_end()
            || code.ascii() == b'['
            || code.ascii() == b']' && is_blank
        {
            return false;
        }
        if code.ascii() == b']' {
            t.exit();
            t.mark(marker);
            t.exit();
            return true;
        }
        if code.is_line_ending() {
            t.mark(Kind::LineEnding);
            continue;
        }
        t.enter(Kind::Chunk(Inside::String));
        loop {
            let code = t.peek().await;
            if code.ends_line() || matches!(code.ascii(), b'[' | b']') {
                break;
            }
            size += code.units();
            if size > LABEL_MAX + 1 {
                break;
            }
            t.consume();
            is_blank &= code.is_space();
            if code.ascii() == b'\\' && matches!(t.peek().await.ascii(), b'[' | b'\\' | b']') {
                t.consume();
                size += 1;
            }
        }
        t.exit();
    }
}

#[derive(Clone, Copy)]
pub enum Address {
    Definition,
    Resource,
}

pub async fn address(t: &Tokenizer, of: Address, parentheses_max: usize) -> bool {
    let [whole, literal, literal_marker, raw, string] = match of {
        Address::Definition => [
            Kind::DefinitionDestination,
            Kind::DefinitionDestinationLiteral,
            Kind::DefinitionDestinationLiteralMarker,
            Kind::DefinitionDestinationRaw,
            Kind::DefinitionDestinationString,
        ],
        Address::Resource => [
            Kind::ResourceDestination,
            Kind::ResourceDestinationLiteral,
            Kind::ResourceDestinationLiteralMarker,
            Kind::ResourceDestinationRaw,
            Kind::ResourceDestinationString,
        ],
    };
    let code = t.peek().await;
    if code.ascii() == b'<' {
        t.enter(whole);
        t.enter(literal);
        t.mark(literal_marker);
        if t.peek().await.ascii() != b'>' {
            t.enter(string);
            t.enter(Kind::Chunk(Inside::String));
            loop {
                let code = t.peek().await;
                if code.ascii() == b'>' {
                    break;
                }
                if code.ascii() == b'<' || code.ends_line() {
                    return false;
                }
                t.consume();
                if code.ascii() == b'\\' && matches!(t.peek().await.ascii(), b'<' | b'>' | b'\\') {
                    t.consume();
                }
            }
            t.exit();
            t.exit();
        }
        t.mark(literal_marker);
        t.exit();
        t.exit();
        return true;
    }
    let is_wrong = |code: Code| code.is_end() || code.ascii() == b' ' || code.is_control();
    if is_wrong(code) || code.ascii() == b')' {
        return false;
    }
    t.enter(whole);
    t.enter(raw);
    t.enter(string);
    t.enter(Kind::Chunk(Inside::String));
    let mut depth = 0;
    loop {
        let code = t.peek().await;
        let c = code.ascii();
        if depth == 0 && (code.is_end() || c == b')' || code.is_line_ending_or_space()) {
            break;
        }
        match c {
            b'(' if depth < parentheses_max => depth += 1,
            b')' => depth -= 1,
            b'(' => return false,
            _ if is_wrong(code) => return false,
            _ => {}
        }
        t.consume();
        if c == b'\\' && matches!(t.peek().await.ascii(), b'(' | b')' | b'\\') {
            t.consume();
        }
    }
    for _ in 0..4 {
        t.exit();
    }
    true
}

#[derive(Clone, Copy)]
pub enum Title {
    Definition,
    Resource,
}

pub async fn title_string(t: &Tokenizer, of: Title) -> bool {
    let (whole, marker, string) = match of {
        Title::Definition => (
            Kind::DefinitionTitle,
            Kind::DefinitionTitleMarker,
            Kind::DefinitionTitleString,
        ),
        Title::Resource => (
            Kind::ResourceTitle,
            Kind::ResourceTitleMarker,
            Kind::ResourceTitleString,
        ),
    };
    let end = match t.peek().await.ascii() {
        c @ (b'"' | b'\'') => c,
        b'(' => b')',
        _ => return false,
    };
    t.enter(whole);
    t.mark(marker);
    if t.peek().await.ascii() != end {
        t.enter(string);
        loop {
            let code = t.peek().await;
            if code.ascii() == end {
                break;
            }
            if code.is_end() {
                return false;
            }
            if code.is_line_ending() {
                t.mark(Kind::LineEnding);
                t.space(Kind::LinePrefix, None).await;
                continue;
            }
            t.enter(Kind::Chunk(Inside::String));
            loop {
                let code = t.peek().await;
                if code.ascii() == end || code.ends_line() {
                    break;
                }
                t.consume();
                let next = t.peek().await.ascii();
                if code.ascii() == b'\\' && (next == end || next == b'\\') {
                    t.consume();
                }
            }
            t.exit();
        }
        t.exit();
    }
    t.mark(marker);
    t.exit();
    true
}
