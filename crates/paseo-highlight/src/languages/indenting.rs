//! What some languages say about indenting. The others only know their brackets.

use crate::Language;

pub enum Rule {
    /// A step more than the line where it starts, but not a line that starts like this.
    Continued { except: fn(&str) -> bool },
    /// What is between brackets.
    Delimited {
        closing: &'static str,
        /// Lines are below what comes after the opening bracket.
        aligns: bool,
    },
}

pub fn rule(language: Language, kind: &str) -> Option<Rule> {
    let delimited = |closing, aligns| Some(Rule::Delimited { closing, aligns });
    match (language, kind) {
        (Language::Nix, "Parenthesized") => delimited(")", true),
        (Language::Nix, "AttrSet") => delimited("}", true),
        (Language::Nix, "List") => delimited("]", true),
        (Language::Nix, "Let") => Some(Rule::Continued {
            except: |line| starts_with_word(line, "in"),
        }),
        (Language::CSharp, "Delim") => Some(Rule::Continued {
            except: |line| {
                starts_with_word(line, "case") || without_indent(line).starts_with("default:")
            },
        }),
        (Language::Hcl, "Block") => delimited("}", false),
        _ => None,
    }
}

/// Whether a line is indented anew, as soon as this is written before the caret.
pub fn is_indented_anew(language: Language, before: &str) -> bool {
    let line = without_indent(before);
    match language {
        Language::Nix => ["in", "}", ")", "]"].contains(&line),
        Language::CSharp => {
            let words = ["else", "catch", "finally", "case"];
            [")", "]", "}"].contains(&line)
                || line.starts_with("default:")
                || words.iter().any(|word| starts_with_word(line, word))
        }
        _ => false,
    }
}

fn without_indent(line: &str) -> &str {
    line.trim_start_matches(crate::syntax::is_space)
}

fn starts_with_word(line: &str, word: &str) -> bool {
    let rest = without_indent(line).strip_prefix(word);
    let is_word = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    rest.is_some_and(|rest| !rest.starts_with(is_word))
}
