//! Paragraphs, and the definitions of links before them.

use super::{
    constructs::{Construct, Field},
    document::TAB_SIZE,
    token::{Inside, Kind},
    tokenizer::Tokenizer,
};

/// Lines that are paragraphs or definitions.
pub async fn content(t: &Tokenizer) -> bool {
    t.enter(Kind::Content);
    let mut chunk = t.enter(Kind::Chunk(Inside::Content));
    loop {
        let code = t.consume_while(|code| !code.is_line_ending()).await;
        if code.is_end() || !t.check(Construct::ContentLine).await {
            t.exit();
            t.exit();
            return true;
        }
        t.consume();
        t.exit();
        let next = t.enter(Kind::Chunk(Inside::Content));
        t.shared.set(chunk, |token| token.next = Some(next));
        chunk = next;
    }
}

/// Whether the next line goes on with it.
pub async fn line(t: &Tokenizer) -> bool {
    t.exit();
    t.mark(Kind::LineEnding);
    t.space(Kind::LinePrefix, None).await;
    if t.peek().await.ends_line() {
        return false;
    }
    t.size_before(Kind::LinePrefix) >= TAB_SIZE || !t.is_interrupted().await
}

/// Tells the definitions from the paragraph after them.
pub async fn read(t: &Tokenizer) {
    while t.attempt_any(Field::ContentInitial).await {
        if t.peek().await.is_end() {
            t.consume();
            return;
        }
        t.mark(Kind::LineEnding);
        t.space(Kind::LinePrefix, None).await;
    }
    t.enter(Kind::Paragraph);
    let mut previous = None;
    loop {
        let chunk = t.enter(Kind::Chunk(Inside::Text));
        if let Some(previous) = previous.replace(chunk) {
            t.shared.set(previous, |token| token.next = Some(chunk));
        }
        let code = t.consume_while(|code| !code.is_line_ending()).await;
        if code.is_end() {
            t.exit();
            t.exit();
            t.consume();
            return;
        }
        t.consume();
        t.exit();
        t.peek().await;
    }
}
