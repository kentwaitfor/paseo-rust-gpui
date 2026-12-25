//! The blocks of the document or of a quote or list item, line by line.

use super::{
    constructs::{Construct, Field},
    token::Kind,
    tokenizer::Tokenizer,
};

pub async fn read(t: &Tokenizer) {
    loop {
        let ending = if t.attempt(Construct::BlankLine).await {
            Kind::LineEndingBlank
        } else {
            if !t.attempt_any(Field::FlowInitial).await {
                t.space(Kind::LinePrefix, None).await;
                if !t.attempt_any(Field::Flow).await {
                    t.attempt(Construct::Content).await;
                }
            }
            Kind::LineEnding
        };
        if t.peek().await.is_end() {
            t.consume();
            return;
        }
        t.mark(ending);
        t.current.set(None);
    }
}

pub async fn blank_line(t: &Tokenizer) -> bool {
    t.space(Kind::LinePrefix, None).await;
    t.peek().await.ends_line()
}

pub async fn same_container_line(t: &Tokenizer) -> bool {
    if !t.peek().await.is_line_ending() {
        return false;
    }
    t.mark(Kind::LineEnding);
    t.peek().await;
    !t.is_lazy_line()
}
