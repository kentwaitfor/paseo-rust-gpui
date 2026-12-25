//! A tag or other HTML inside text.

use super::{code::Code, document::TAB_SIZE, token::Kind, tokenizer::Tokenizer};

const CDATA: &[u8] = b"CDATA[";

pub async fn tag(t: &Tokenizer) -> bool {
    t.enter(Kind::HtmlText);
    t.enter(Kind::HtmlTextData);
    t.consume();
    let code = t.peek().await;
    let found = match code.ascii() {
        b'!' => {
            t.consume();
            let code = t.peek().await;
            match code.ascii() {
                b'-' => {
                    t.consume();
                    comment(t).await
                }
                b'[' => {
                    t.consume();
                    cdata(t).await
                }
                _ if code.is_alpha() => until(t, b'>').await,
                _ => false,
            }
        }
        b'?' => {
            t.consume();
            instruction(t).await
        }
        b'/' => {
            t.consume();
            if t.peek().await.is_alpha() {
                name(t).await;
                spaces(t).await;
                true
            } else {
                false
            }
        }
        _ if code.is_alpha() => {
            let code = name(t).await;
            (matches!(code.ascii(), b'/' | b'>') || code.is_line_ending_or_space())
                && attributes(t).await
        }
        _ => false,
    };
    if !found || t.peek().await.ascii() != b'>' {
        return false;
    }
    t.consume();
    t.exit();
    t.exit();
    true
}

/// Goes past a code, which may end the line. The spaces before the next line are not part of the HTML.
async fn step(t: &Tokenizer) {
    if t.peek().await.is_line_ending() {
        t.exit();
        t.mark(Kind::LineEnding);
        t.space(Kind::LinePrefix, Some(TAB_SIZE - 1)).await;
        t.peek().await;
        t.enter(Kind::HtmlTextData);
    } else {
        t.consume();
    }
}

/// Goes on to a character of ASCII, and says whether it is there.
async fn until(t: &Tokenizer, end: u8) -> bool {
    loop {
        let code = t.peek().await;
        if code.is_end() || code.ascii() == end {
            return !code.is_end();
        }
        step(t).await;
    }
}

async fn comment(t: &Tokenizer) -> bool {
    if t.peek().await.ascii() != b'-' {
        return false;
    }
    t.consume();
    // `<!-->` and `<!--->` are complete.
    loop {
        if t.peek().await.ascii() == b'>' {
            return true;
        }
        if t.peek().await.ascii() == b'-' {
            t.consume();
            continue;
        }
        loop {
            if !until(t, b'-').await {
                return false;
            }
            t.consume();
            if t.peek().await.ascii() == b'-' {
                t.consume();
                break;
            }
        }
    }
}

async fn cdata(t: &Tokenizer) -> bool {
    for &expected in CDATA {
        if t.peek().await.ascii() != expected {
            return false;
        }
        t.consume();
    }
    loop {
        if !until(t, b']').await {
            return false;
        }
        t.consume();
        if t.peek().await.ascii() == b']' {
            t.consume_while(|code| code.ascii() == b']').await;
            if t.peek().await.ascii() == b'>' {
                return true;
            }
        }
    }
}

async fn instruction(t: &Tokenizer) -> bool {
    loop {
        if !until(t, b'?').await {
            return false;
        }
        t.consume();
        if t.peek().await.ascii() == b'>' {
            return true;
        }
    }
}

async fn name(t: &Tokenizer) -> Code {
    t.consume_while(|code| code.ascii() == b'-' || code.is_alphanumeric())
        .await
}

async fn spaces(t: &Tokenizer) -> Code {
    loop {
        let code = t.peek().await;
        if !code.is_line_ending_or_space() {
            return code;
        }
        step(t).await;
    }
}

async fn attributes(t: &Tokenizer) -> bool {
    loop {
        let code = spaces(t).await;
        if code.ascii() == b'/' {
            t.consume();
            return true;
        }
        if !(matches!(code.ascii(), b':' | b'_') || code.is_alpha()) {
            return true;
        }
        let is_name = |code: Code| {
            matches!(code.ascii(), b'-' | b'.' | b':' | b'_') || code.is_alphanumeric()
        };
        t.consume_while(is_name).await;
        if spaces(t).await.ascii() != b'=' {
            continue;
        }
        t.consume();
        let code = spaces(t).await;
        match code.ascii() {
            b'<' | b'=' | b'>' | b'`' => return false,
            _ if code.is_end() => return false,
            quote @ (b'"' | b'\'') => {
                t.consume();
                if !until(t, quote).await {
                    return false;
                }
                t.consume();
            }
            _ => {
                t.consume();
                let ends = |code: Code| {
                    matches!(code.ascii(), b'/' | b'>') || code.is_line_ending_or_space()
                };
                let is_wrong =
                    |code: Code| matches!(code.ascii(), b'"' | b'\'' | b'<' | b'=' | b'`');
                t.consume_while(|code| !ends(code) && !is_wrong(code)).await;
            }
        }
        let code = t.peek().await;
        if !(matches!(code.ascii(), b'/' | b'>') || code.is_line_ending_or_space()) {
            return false;
        }
    }
}
