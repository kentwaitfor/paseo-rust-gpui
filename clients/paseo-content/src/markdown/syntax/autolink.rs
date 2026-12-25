//! Addresses between `<` and `>`.

use super::{code::Code, token::Kind, tokenizer::Tokenizer};

const SCHEME_MAX: usize = 32;
const DOMAIN_PART_MAX: usize = 63;

pub async fn autolink(t: &Tokenizer) -> bool {
    t.enter(Kind::Autolink);
    t.mark(Kind::AutolinkMarker);
    t.peek().await;
    let address = t.enter(Kind::AutolinkProtocol);
    let starts_scheme = t.peek().await.is_alpha();
    if starts_scheme {
        t.consume();
        let start = t.now().index;
        let is_scheme =
            |code: Code| matches!(code.ascii(), b'+' | b'-' | b'.') || code.is_alphanumeric();
        while is_scheme(t.peek().await) && t.now().index - start < SCHEME_MAX - 1 {
            t.consume();
        }
        if t.now().index > start && t.peek().await.ascii() == b':' {
            t.consume();
            let is_url =
                |code: Code| !matches!(code.ascii(), b' ' | b'<' | b'>') && !code.is_control();
            if t.consume_while(is_url).await.ascii() != b'>' {
                return false;
            }
            return close(t);
        }
    }
    if !starts_scheme && t.peek().await.ascii() == b'@' {
        return false;
    }
    if t.consume_while(Code::is_atext).await.ascii() != b'@' {
        return false;
    }
    loop {
        // After `@` or `.`.
        t.consume();
        if !t.peek().await.is_alphanumeric() {
            return false;
        }
        let start = t.now().index;
        let mut last = 0;
        let code = loop {
            let code = t.peek().await;
            if !(code.ascii() == b'-' || code.is_alphanumeric())
                || t.now().index - start == DOMAIN_PART_MAX
            {
                break code;
            }
            last = code.ascii();
            t.consume();
        };
        match code.ascii() {
            _ if last == b'-' => return false,
            b'.' => {}
            b'>' => {
                t.shared
                    .set(address, |token| token.kind = Kind::AutolinkEmail);
                return close(t);
            }
            _ => return false,
        }
    }
}

fn close(t: &Tokenizer) -> bool {
    t.exit();
    t.mark(Kind::AutolinkMarker);
    t.exit();
    true
}
