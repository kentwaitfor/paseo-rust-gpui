//! The languages, each with the tables of its grammar and the tokenizers that were written by hand for it.

use std::ops::Range;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::Language;
use crate::lezer::{Grammar, Parse, ReadTree, spec::Spec};
use crate::parsed::Parsed;
use crate::stream::{Mode, Reader};

mod astro;
mod braces;
mod characters;
mod clike;
mod cmake;
mod cpp;
mod csharp;
mod css;
mod diff;
mod dockerfile;
mod elixir;
mod embedded;
mod go;
mod groovy;
mod hcl;
mod html;
pub mod indenting;
mod java;
mod javascript;
mod json;
mod letters;
mod lua;
mod markdown;
mod markup;
mod nesting;
mod nix;
mod perl;
mod php;
mod powershell;
mod properties;
mod protobuf;
mod python;
mod r;
mod ruby;
mod rust;
mod shell;
mod sql;
mod stex;
mod svelte;
mod swift;
mod toml;
mod vue;
mod xml;
mod yaml;

/// Reads code a step at a time.
pub trait Reading {
    /// Reads one more token. Returns everything at the end.
    fn advance(&mut self) -> Option<Parsed>;

    /// Reads only as far as this place and a little more.
    fn stop_at(&mut self, pos: usize);
}

impl<R: ReadTree + ?Sized> Reading for Box<R> {
    fn advance(&mut self) -> Option<Parsed> {
        ReadTree::advance(&mut **self).map(Parsed::Tree)
    }

    fn stop_at(&mut self, pos: usize) {
        ReadTree::stop_at(&mut **self, pos);
    }
}

impl<M: Mode> Reading for Reader<M> {
    fn advance(&mut self) -> Option<Parsed> {
        Reader::advance(self).map(Parsed::Tokens)
    }

    fn stop_at(&mut self, pos: usize) {
        Reader::stop_at(self, pos);
    }
}

type Tables<C> = OnceLock<Grammar<C>>;

/// Starts to read some parts of a text.
fn read<C: Clone + 'static>(
    tables: &'static Tables<C>,
    spec: &'static Spec<C>,
    dialects: &[&str],
    text: Rc<[u16]>,
    ranges: Vec<Range<usize>>,
) -> Box<dyn ReadTree> {
    let grammar = tables.get_or_init(|| Grammar::new(spec, dialects));
    Box::new(Parse::new(grammar, text, ranges))
}

/// Starts to read a text with the grammar in the module of a language.
macro_rules! read_all {
    ($language:ident, $code:expr) => {{
        static TABLES: Tables<$language::Context> = OnceLock::new();
        let code: Rc<[u16]> = $code;
        let all = 0..code.len();
        read(&TABLES, &$language::SPEC, &[], code, vec![all])
    }};
}

/// A page, without what its scripts and styles are.
fn html(code: Rc<[u16]>) -> Box<dyn ReadTree> {
    read_all!(html, code)
}

fn svelte_page(code: Rc<[u16]>) -> Box<dyn ReadTree> {
    read_all!(svelte, code)
}

/// Starts to read code.
pub fn start(language: Language, code: Rc<[u16]>) -> Box<dyn Reading> {
    macro_rules! read {
        ($language:ident) => {
            Box::new(read_all!($language, code))
        };
    }
    macro_rules! embedded {
        ($language:ident) => {{
            let all = 0..code.len();
            Box::new(embedded::$language(code, vec![all]))
        }};
    }
    macro_rules! lines {
        ($mode:ty) => {
            Box::new(Reader::<$mode>::new(code))
        };
    }
    match language {
        Language::JavaScript => embedded!(javascript),
        Language::Jsx => embedded!(jsx),
        Language::TypeScript => embedded!(typescript),
        Language::Tsx => embedded!(tsx),
        Language::Json => read!(json),
        Language::Css | Language::Scss => embedded!(css),
        Language::Python => read!(python),
        Language::Go => read!(go),
        Language::Rust => read!(rust),
        Language::Cpp => read!(cpp),
        Language::Java => read!(java),
        Language::Yaml => read!(yaml),
        Language::Xml => read!(xml),
        Language::Html => read!(html),
        Language::Svelte => Box::new(Box::new(svelte::start(code))),
        Language::Astro => Box::new(Box::new(astro::start(code))),
        Language::Vue => Box::new(Box::new(vue::start(code))),
        Language::Php => read!(php),
        Language::CSharp => read!(csharp),
        Language::Nix => read!(nix),
        Language::Hcl => read!(hcl),
        Language::Elixir => read!(elixir),
        Language::Shell => lines!(shell::Shell),
        Language::Dockerfile => lines!(dockerfile::Dockerfile),
        Language::Swift => lines!(swift::Swift),
        Language::Dart => lines!(clike::Clike<clike::Dart>),
        Language::Diff => lines!(diff::Diff),
        Language::Ruby => lines!(ruby::Ruby),
        Language::Kotlin => lines!(clike::Clike<clike::Kotlin>),
        Language::Scala => lines!(clike::Clike<clike::Scala>),
        Language::Toml => lines!(toml::Toml),
        Language::Sql => lines!(sql::Sql),
        Language::Lua => lines!(lua::Lua),
        Language::Protobuf => lines!(protobuf::Protobuf),
        Language::PowerShell => lines!(powershell::PowerShell),
        Language::Groovy => lines!(groovy::Groovy),
        Language::CMake => lines!(cmake::CMake),
        Language::Properties => lines!(properties::Properties),
        Language::R => lines!(r::R),
        Language::Perl => lines!(perl::Perl),
        Language::Latex => lines!(stex::Stex),
        Language::Markdown | Language::Mdx => {
            Box::new(Box::new(markdown::Markdown::new(code)) as Box<dyn ReadTree>)
        }
    }
}
