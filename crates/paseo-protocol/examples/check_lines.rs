//! Reads `<root>\t<message>` lines and answers each with what this crate makes of it.
//! `tools/protocol-gen` compares the answers with the original's.

use std::io::{BufRead, BufWriter, Write, stdin, stdout};

use paseo_protocol::{
    ClientFrame, DaemonFrame, DecodeError, SchemaRoot, TunnelReply, decode, encode,
};

fn answer<T: SchemaRoot + serde::de::DeserializeOwned + serde::Serialize>(json: &str) -> String {
    match decode::<T>(json) {
        Ok(decoded) => format!(
            "ok\t{}\t{}",
            decoded.skipped.len(),
            encode(&decoded.message).unwrap()
        ),
        Err(DecodeError::Invalid {
            unknown_variant: true,
            issues,
        }) => format!("unknown\t{issues:?}"),
        Err(DecodeError::Mismatch(error)) => format!("mismatch\t{error}"),
        Err(error) => format!("invalid\t{:?}", error.to_string()),
    }
}

fn main() {
    let mut out = BufWriter::new(stdout().lock());
    for line in stdin().lock().lines() {
        let line = line.unwrap();
        let (root, json) = line.split_once('\t').expect("a root and a message");
        let answer = match root {
            "ClientFrame" => answer::<ClientFrame>(json),
            "DaemonFrame" => answer::<DaemonFrame>(json),
            "TunnelReply" => answer::<TunnelReply>(json),
            other => panic!("no root named {other}"),
        };
        writeln!(out, "{answer}").unwrap();
    }
}
