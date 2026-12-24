// Regenerates crates/paseo-protocol/src/generated from the pinned @getpaseo/protocol package.

import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { buildIr } from "./load.ts";
import { writeRust } from "./rust.ts";

const out = new URL("../../../crates/paseo-protocol/src/generated/", import.meta.url).pathname;
const version = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")).dependencies[
  "@getpaseo/protocol"
];

const ir = await buildIr();
mkdirSync(out, { recursive: true });
const header = `// Generated from @getpaseo/protocol ${version} by tools/protocol-gen. Do not edit.\n
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::wire::{False, Number, True};

/// The Paseo release these messages come from.
pub const PASEO_VERSION: &str = "${version}";
`;
writeFileSync(`${out}types.rs`, `${header}\n${writeRust(ir)}`);
writeFileSync(
  `${out}schema.json`,
  `{"roots":${JSON.stringify(ir.roots)},"nodes":[\n${ir.nodes.map((node) => JSON.stringify(node)).join(",\n")}\n]}\n`,
);
execFileSync("rustfmt", ["--edition", "2024", `${out}types.rs`], { stdio: "inherit" });
console.log(`Wrote ${ir.nodes.length} nodes and ${Object.keys(ir.roots).length} roots from Paseo ${version}.`);
