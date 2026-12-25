//! The colors of code blocks.

use paseo_highlight::{Styles, highlight};

/// Above this, coloring could make people wait.
pub(crate) const MAX_COLORED: usize = 100_000;

/// How long each piece of a line is, and what it is.
pub(crate) type Pieces = Vec<(usize, Option<Styles>)>;

/// The pieces of each line, if the code has colors.
pub(crate) fn colored(code: &str, language: Option<&str>) -> Option<Vec<Pieces>> {
    let file = language.and_then(extension)?;
    if code.encode_utf16().count() > MAX_COLORED {
        return None;
    }
    Some(pieces(code, &file))
}

/// The pieces of each line of a file.
pub(crate) fn pieces(code: &str, path: &str) -> Vec<Pieces> {
    let lines = highlight(code, path).into_iter();
    let pieces = lines.map(|line| {
        line.into_iter()
            .map(|token| (token.text.len(), token.styles))
    });
    pieces.map(Iterator::collect).collect()
}

/// The extension that files in the language of a code block have.
fn extension(language: &str) -> Option<String> {
    let first = language.split_whitespace().next()?.to_lowercase();
    let name = first.strip_prefix('.').unwrap_or(&first);
    let extension = match name {
        "typescript" => "ts",
        "javascript" => "js",
        "python" => "py",
        "rust" => "rs",
        "golang" => "go",
        "c++" => "cpp",
        "csharp" | "c#" => "cs",
        "objc" | "objective-c" => "m",
        "markdown" => "md",
        "elixir" => "ex",
        "terraform" => "tf",
        "shell" => "sh",
        "ruby" => "rb",
        "kotlin" => "kt",
        "powershell" | "pwsh" => "ps1",
        "protobuf" => "proto",
        "perl" => "pl",
        "latex" | "stex" => "tex",
        name => name,
    };
    Some(extension.to_owned())
}
