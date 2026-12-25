//! Does the steps that come on stdin, one JSON list in a line, and writes the result of each in a line. For
//! `compare/preparation.mjs`.

use std::io::{BufWriter, Write, read_to_string, stdin, stdout};

#[path = "../tests/common/mod.rs"]
mod common;
#[path = "../tests/common/preparation.rs"]
mod preparation;

fn main() -> std::io::Result<()> {
    let mut output = BufWriter::new(stdout().lock());
    for line in read_to_string(stdin())?.lines() {
        let case = serde_json::from_str(line).expect("a case in JSON");
        writeln!(output, "{}", preparation::run(&case))?;
    }
    output.flush()
}
