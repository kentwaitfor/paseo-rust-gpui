//! Reads documents from the standard input, with the character 1 between them, and writes the tree of each in a line.
//! The one argument says whether line breaks are `hard` or `soft`. For `compare/markdown.mjs`.

use std::io::{BufWriter, Read, Write};

use paseo_content::markdown::{Breaks, parse};

#[path = "../tests/common/mod.rs"]
mod common;

fn main() -> std::io::Result<()> {
    let breaks = if std::env::args().nth(1).as_deref() == Some("hard") {
        Breaks::Hard
    } else {
        Breaks::Soft
    };
    let mut documents = String::new();
    std::io::stdin().read_to_string(&mut documents)?;
    let mut output = BufWriter::new(std::io::stdout().lock());
    for document in documents.split('\u{1}') {
        writeln!(output, "{}", common::to_json(&parse(document, breaks)))?;
    }
    output.flush()
}
