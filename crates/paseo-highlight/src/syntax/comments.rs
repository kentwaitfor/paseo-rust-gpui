//! How a comment is written at a place in code.

use super::{Structure, Syntax};
use crate::Language;
use crate::lezer::{Index, Nodes, Side};

/// The marks of comments. Without any, nothing can be commented out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Comments {
    /// It goes to the end of the line.
    pub line: Option<&'static str>,
    /// It ends where the second mark is.
    pub block: Option<(&'static str, &'static str)>,
}

impl Comments {
    const NONE: Self = Self {
        line: None,
        block: None,
    };
    const HASH: Self = Self {
        line: Some("#"),
        block: None,
    };
    const LIKE_C: Self = Self {
        line: Some("//"),
        block: Some(("/*", "*/")),
    };
    const JSX: Self = Self::blocks("{/*", "*/}");

    const fn blocks(open: &'static str, close: &'static str) -> Self {
        Self {
            line: None,
            block: Some((open, close)),
        }
    }
}

impl Language {
    /// The marks that Paseo uses in most of a file.
    pub const fn comments(self) -> Comments {
        match self {
            Self::JavaScript
            | Self::Jsx
            | Self::TypeScript
            | Self::Tsx
            | Self::Cpp
            | Self::Scss
            | Self::Java
            | Self::Go
            | Self::Php
            | Self::Rust
            | Self::Swift
            | Self::Dart
            | Self::Kotlin
            | Self::Scala
            | Self::Groovy
            | Self::CSharp => Comments::LIKE_C,
            Self::Css => Comments::blocks("/*", "*/"),
            Self::Html | Self::Svelte | Self::Xml | Self::Markdown => {
                Comments::blocks("<!--", "-->")
            }
            Self::Mdx => Comments::JSX,
            Self::Python
            | Self::Yaml
            | Self::Shell
            | Self::Dockerfile
            | Self::Ruby
            | Self::Toml
            | Self::R
            | Self::Perl
            | Self::Elixir => Comments::HASH,
            Self::Nix | Self::Hcl => Comments {
                line: Some("#"),
                block: Some(("/*", "*/")),
            },
            Self::PowerShell => Comments {
                line: Some("#"),
                block: Some(("<#", "#>")),
            },
            Self::Sql => Comments {
                line: Some("--"),
                block: Some(("/*", "*/")),
            },
            Self::Lua => Comments {
                line: Some("--"),
                block: Some(("--[[", "]]--")),
            },
            Self::Latex => Comments {
                line: Some("%"),
                block: None,
            },
            // Some of them have comments, but Paseo does not know how they are written.
            Self::Json
            | Self::Astro
            | Self::Vue
            | Self::Diff
            | Self::Protobuf
            | Self::CMake
            | Self::Properties => Comments::NONE,
        }
    }
}

impl Syntax {
    /// The marks at a place, while the caret is at another one.
    pub fn comments(&self, place: usize, caret: usize) -> Comments {
        let Some(language) = self.language else {
            return Comments::NONE;
        };
        let Structure::Tree(nodes) = &self.structure else {
            return language.comments();
        };
        let at = self.code.unit(place);
        if nodes.is_embedded(at) {
            return Comments::NONE;
        }
        let own = nodes.resolve(0, at, Side::After);
        match language {
            Language::Jsx | Language::Tsx => {
                let element = self.element_at_line(nodes, own, self.code.unit(caret));
                if element.is_some_and(|element| self.spans_lines(nodes, element)) {
                    // One half of it would stay.
                    Comments::NONE
                } else if is_child(nodes, own) {
                    Comments::JSX
                } else {
                    Comments::LIKE_C
                }
            }
            Language::Html
                if ["ScriptText", "StyleText", "TextareaText"].contains(&nodes.kind(own).name) =>
            {
                Comments::NONE
            }
            _ => language.comments(),
        }
    }

    fn spans_lines(&self, nodes: &Nodes, element: Index) -> bool {
        let range = nodes.range(element);
        self.code.line_end(range.start) < range.end
    }

    /// The element between others with a tag at the start of the caret's line.
    fn element_at_line(&self, nodes: &Nodes, own: Index, caret: usize) -> Option<Index> {
        match nodes.kind(own).name {
            "JSXStartTag" | "JSXStartCloseTag" if is_child(nodes, own) => {
                nodes.parent(nodes.parent(own)?)
            }
            "JSXText" => {
                let element = nodes.next(own)?;
                let start = nodes.range(element).start;
                let line = self.code.line_start(caret)..=self.code.line_end(caret);
                let is_first = nodes.kind(element).name == "JSXElement"
                    && line.contains(&start)
                    && self.code.after_spaces(*line.start()..start) == start;
                is_first.then_some(element)
            }
            _ => None,
        }
    }
}

/// Whether it is something between two tags, where `//` would be a text.
fn is_child(nodes: &Nodes, own: Index) -> bool {
    let child = match nodes.kind(own).name {
        "JSXText" => Some(own),
        "{" | "JSXStartCloseTag" => nodes.parent(own),
        "JSXStartTag" => nodes.parent(own).and_then(|tag| nodes.parent(tag)),
        _ => None,
    };
    let around = child.and_then(|child| nodes.parent(child));
    around.is_some_and(|around| nodes.kind(around).name == "JSXElement")
}
