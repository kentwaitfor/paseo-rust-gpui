//! The languages, each with the tables of its grammar and the tokenizers that were written by hand for it.

use std::rc::Rc;
use std::sync::OnceLock;

use crate::Language;
use crate::lezer::{Grammar, Parse, Tree, spec::Spec};

mod characters;
mod cpp;
mod css;
mod go;
mod java;
mod javascript;
mod json;
mod nesting;
mod php;
mod python;
mod rust;
mod xml;
mod yaml;

/// Reads code a step at a time.
pub trait Reading {
    /// Reads one more token. Returns the tree at the end.
    fn advance(&mut self) -> Option<Tree>;

    /// Reads only as far as this place and a little more.
    fn stop_at(&mut self, pos: usize);
}

impl<C: Clone> Reading for Parse<C> {
    fn advance(&mut self) -> Option<Tree> {
        Parse::advance(self)
    }

    fn stop_at(&mut self, pos: usize) {
        Parse::stop_at(self, pos);
    }
}

type Tables<C> = OnceLock<Grammar<C>>;

fn read<C: Clone + 'static>(
    tables: &'static Tables<C>,
    spec: &'static Spec<C>,
    dialects: &[&str],
    code: Rc<[u16]>,
) -> Box<dyn Reading> {
    let grammar = tables.get_or_init(|| Grammar::new(spec, dialects));
    let all = 0..code.len();
    Box::new(Parse::new(grammar, code, vec![all]))
}

/// Starts to read code, unless its language is not added yet.
pub fn start(language: Language, code: Rc<[u16]>) -> Option<Box<dyn Reading>> {
    macro_rules! read {
        ($language:ident $(, $dialect:literal)*) => {{
            static TABLES: Tables<$language::Context> = OnceLock::new();
            read(&TABLES, &$language::SPEC, &[$($dialect),*], code)
        }};
    }
    Some(match language {
        Language::JavaScript => read!(javascript),
        Language::Jsx => read!(javascript, "jsx"),
        Language::TypeScript => read!(javascript, "ts"),
        Language::Tsx => read!(javascript, "ts", "jsx"),
        Language::Json => read!(json),
        Language::Css | Language::Scss => read!(css),
        Language::Python => read!(python),
        Language::Go => read!(go),
        Language::Rust => read!(rust),
        Language::Cpp => read!(cpp),
        Language::Java => read!(java),
        Language::Yaml => read!(yaml),
        Language::Xml => read!(xml),
        Language::Php => read!(php),
        _ => return None,
    })
}
