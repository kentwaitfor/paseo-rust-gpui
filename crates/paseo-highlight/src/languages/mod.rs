//! The languages, each with the tables of its grammar and the tokenizers that were written by hand for it.

use std::rc::Rc;
use std::sync::OnceLock;

use crate::Language;
use crate::lezer::{Grammar, Parse, spec::Spec};
use crate::parsed::Parsed;
use crate::stream::{Mode, Reader};

mod characters;
mod clike;
mod cmake;
mod cpp;
mod csharp;
mod css;
mod diff;
mod dockerfile;
mod elixir;
mod go;
mod groovy;
mod hcl;
mod java;
mod javascript;
mod json;
mod letters;
mod lua;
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
mod swift;
mod toml;
mod xml;
mod yaml;

/// Reads code a step at a time.
pub trait Reading {
    /// Reads one more token. Returns everything at the end.
    fn advance(&mut self) -> Option<Parsed>;

    /// Reads only as far as this place and a little more.
    fn stop_at(&mut self, pos: usize);
}

impl<C: Clone> Reading for Parse<C> {
    fn advance(&mut self) -> Option<Parsed> {
        Parse::advance(self).map(Parsed::Tree)
    }

    fn stop_at(&mut self, pos: usize) {
        Parse::stop_at(self, pos);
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
    macro_rules! lines {
        ($mode:ty) => {
            Box::new(Reader::<$mode>::new(code))
        };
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
        _ => return None,
    })
}
