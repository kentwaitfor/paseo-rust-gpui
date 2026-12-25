//! Code between fences, and indented code.

use super::{
    constructs::Construct,
    document::TAB_SIZE,
    token::{Inside, Kind},
    tokenizer::Tokenizer,
};

const FENCE_MIN: usize = 3;

pub async fn fenced(t: &Tokenizer, interrupt: bool) -> bool {
    let indent = t.size_before(Kind::LinePrefix);
    let marker = t.peek().await;
    t.enter(Kind::CodeFenced);
    t.enter(Kind::CodeFencedFence);
    let sequence = t.enter(Kind::CodeFencedFenceSequence);
    t.consume_while(|code| code == marker).await;
    let size = t.now().index - t.shared.start(sequence).index;
    if size < FENCE_MIN {
        return false;
    }
    t.exit();
    t.space(Kind::Whitespace, None).await;
    let fits = |code| marker.ascii() != b'`' || code != marker;
    if !t.peek().await.ends_line() {
        t.enter(Kind::CodeFencedFenceInfo);
        t.enter(Kind::Chunk(Inside::String));
        let code = t
            .consume_while(|code| !code.is_line_ending_or_space() && fits(code))
            .await;
        if !code.is_end() && !fits(code) {
            return false;
        }
        t.exit();
        t.exit();
        t.space(Kind::Whitespace, None).await;
    }
    if !t.peek().await.ends_line() {
        t.enter(Kind::CodeFencedFenceMeta);
        t.enter(Kind::Chunk(Inside::String));
        let code = t
            .consume_while(|code| !code.is_line_ending() && fits(code))
            .await;
        if !code.ends_line() {
            return false;
        }
        t.exit();
        t.exit();
    }
    t.exit();
    if interrupt {
        return true;
    }
    while t.check(Construct::SameContainerLine).await {
        if t.attempt(Construct::ClosingFence {
            marker: marker.ascii(),
            size,
        })
        .await
        {
            break;
        }
        t.mark(Kind::LineEnding);
        if indent > 0 {
            t.space(Kind::LinePrefix, Some(indent)).await;
        }
        if !t.peek().await.ends_line() {
            t.enter(Kind::CodeFlowValue);
            t.consume_while(|code| !code.is_line_ending()).await;
            t.exit();
        }
    }
    t.exit();
    true
}

pub async fn closing_fence(t: &Tokenizer, marker: u8, size: usize) -> bool {
    t.mark(Kind::LineEnding);
    t.peek().await;
    t.enter(Kind::CodeFencedFence);
    t.space(Kind::LinePrefix, Some(TAB_SIZE - 1)).await;
    if t.peek().await.ascii() != marker {
        return false;
    }
    let sequence = t.enter(Kind::CodeFencedFenceSequence);
    t.consume_while(|code| code.ascii() == marker).await;
    if t.now().index - t.shared.start(sequence).index < size {
        return false;
    }
    t.exit();
    t.space(Kind::Whitespace, None).await;
    if !t.peek().await.ends_line() {
        return false;
    }
    t.exit();
    true
}

pub async fn indented(t: &Tokenizer) -> bool {
    t.enter(Kind::CodeIndented);
    t.space(Kind::LinePrefix, Some(TAB_SIZE)).await;
    t.peek().await;
    if t.size_before(Kind::LinePrefix) < TAB_SIZE {
        return false;
    }
    loop {
        let code = t.peek().await;
        if code.is_end() || code.is_line_ending() && !t.attempt(Construct::CodeIndentedLine).await {
            t.exit();
            return true;
        }
        if !t.peek().await.ends_line() {
            t.enter(Kind::CodeFlowValue);
            t.consume_while(|code| !code.is_line_ending()).await;
            t.exit();
        }
    }
}

/// The start of a further line, also after blank lines.
pub async fn indented_line(t: &Tokenizer) -> bool {
    loop {
        let code = t.peek().await;
        if t.is_lazy_line() {
            return false;
        }
        if code.is_line_ending() {
            t.mark(Kind::LineEnding);
            continue;
        }
        t.space(Kind::LinePrefix, Some(TAB_SIZE)).await;
        let code = t.peek().await;
        if t.size_before(Kind::LinePrefix) >= TAB_SIZE {
            return true;
        }
        if !code.is_line_ending() {
            return false;
        }
    }
}
