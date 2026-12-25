// Writes the tables of the grammars that Paseo's own package uses as Rust, one file for each language.
// It takes them from the copy that parity installs:
//
//   npm ci --prefix parity
//   node crates/paseo-highlight/compare/grammars.mjs

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { pathToFileURL } from "node:url";

const LANGUAGES = path.resolve(import.meta.dirname, "../src/languages");
const parity = createRequire(path.resolve(import.meta.dirname, "../../../parity/package.json"));
const highlight = parity.resolve("@getpaseo/highlight");
const ofPackage = createRequire(highlight);
const load = (file) => import(pathToFileURL(file).href);
/** The ES module of a package, since its tables are only there in readable form. */
const module = (name) => path.join(path.dirname(ofPackage.resolve(name)), "index.js");

/** Each language's folder here, where its grammar comes from, and what the comment on top says about it. */
const GRAMMARS = [
  ["javascript", module("@lezer/javascript"), "@lezer/javascript"],
  ["json", module("@lezer/json"), "@lezer/json"],
  ["css", module("@lezer/css"), "@lezer/css"],
  ["python", module("@lezer/python"), "@lezer/python"],
  ["go", module("@lezer/go"), "@lezer/go"],
  ["rust", module("@lezer/rust"), "@lezer/rust"],
  ["cpp", module("@lezer/cpp"), "@lezer/cpp"],
  ["java", module("@lezer/java"), "@lezer/java"],
  ["yaml", module("@lezer/yaml"), "@lezer/yaml"],
  ["xml", module("@lezer/xml"), "@lezer/xml"],
  ["php", module("@lezer/php"), "@lezer/php"],
  ["csharp", path.join(path.dirname(highlight), "csharp/parser.js"), "@replit/codemirror-lang-csharp"],
  ["nix", path.join(path.dirname(highlight), "nix/parser.js"), "@replit/codemirror-lang-nix"],
  ["hcl", path.join(path.dirname(highlight), "hcl/parser.js"), "codemirror-lang-hcl"],
  ["elixir", module("lezer-elixir"), "lezer-elixir"],
  ["html", module("@lezer/html"), "@lezer/html"],
  ["svelte", path.join(path.dirname(highlight), "svelte/parser.js"), "@replit/codemirror-lang-svelte"],
];

/** What else can be read than a whole file, where Paseo does so. */
const TOPS = { javascript: ["SingleExpression"] };

const { LRParser } = await load(module("@lezer/lr"));
const { NodeProp } = await load(module("@lezer/common"));
const { staticSyntaxHighlighter } = await load(path.join(path.dirname(highlight), "syntax-roles.js"));
const deserialize = LRParser.deserialize;
let lastSpec;
LRParser.deserialize = (spec) => {
  lastSpec = spec;
  return deserialize(spec);
};

const snake = (name) => name.replace(/\$\d+$/, "").replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();
const text = (value) => JSON.stringify(value);
/** A table as text. Some have characters around an `@` that look like an email address, but are none. */
const table = (value) => text(value).replaceAll("@", "\\x40");
const list = (items) => `&[${items.join(", ")}]`;
const lines = (items) => (items.length ? `&[\n${items.map((item) => `        ${item},\n`).join("")}    ]` : "&[]");
const split = (source, open) => {
  // The parts of a JavaScript list, without those in brackets inside it.
  const parts = [""];
  let depth = 0;
  let quoted = false;
  for (const c of source.slice(source.indexOf(open) + open.length)) {
    if (c === '"') quoted = !quoted;
    if (!quoted) {
      if ("([{".includes(c)) depth++;
      if (")]}".includes(c) && --depth < 0) break;
      if (c === "," && depth === 0) {
        parts.push("");
        continue;
      }
    }
    parts[parts.length - 1] += c;
  }
  return parts.map((part) => part.trim());
};

/** The style rules of a kind of node, the longest path first. */
function rules(type) {
  const found = [];
  const first = Object.values(type.props).find((value) => value && typeof value === "object" && "mode" in value);
  for (let rule = first; rule; rule = rule.next) {
    const styles = staticSyntaxHighlighter.style(rule.tags)?.split(" ") ?? [];
    const mode = ["Opaque", "Inherit", "Normal"][rule.mode];
    found.push(
      `rule(${list((rule.context ?? []).map(text))}, ${mode}, ${list(styles.map((s) => s[0].toUpperCase() + s.slice(1)))})`,
    );
    if (!rule.context) break;
  }
  // Rules without a style matter only if they keep a later or an outer one away.
  return found.every((rule) => rule.endsWith("Normal, &[])")) ? [] : found;
}

/** A kind of node. */
function node(type) {
  const names = (prop, call) => (type.prop(prop) ? `.${call}(${list(type.prop(prop).map(text))})` : "");
  const pair = names(NodeProp.closedBy, "closed_by") + names(NodeProp.openedBy, "opened_by");
  return `node(${text(type.name)}, ${list(rules(type))})${pair}${type.isSkipped ? ".skipped()" : ""}`;
}

for (const [folder, file, origin] of GRAMMARS) {
  const { parser } = await load(file);
  const spec = lastSpec;
  const source = readFileSync(file, "utf8");
  const names = split(source, "tokenizers: [");
  const tokenizers = spec.tokenizers.map((tokenizer, index) => {
    if (typeof tokenizer === "number") return `Group(${tokenizer})`;
    if ("elseToken" in tokenizer) {
      const [data] = split(names[index], "LocalTokenGroup(");
      const otherwise = tokenizer.elseToken === undefined ? "None" : `Some(${tokenizer.elseToken})`;
      return `Local { data: ${data}, precedence: ${tokenizer.precTable}, otherwise: ${otherwise} }`;
    }
    const { contextual, fallback, extend } = tokenizer;
    return `Tokenizer::External(External { read: tokens::${snake(names[index])}, contextual: ${contextual}, fallback: ${fallback}, extend: ${extend} })`;
  });
  const specializers = (spec.specialized ?? []).map(({ term, get, external, extend }) => {
    if (external) {
      return `(${term}, Specializer::External { find: tokens::${snake(external.name)}, extend: ${!!extend} })`;
    }
    const name = /=> (\w+)(?:\[|\.get\()/.exec(get.toString())[1];
    const found = new RegExp(`const ${name} = ((?:new Map\\()?[[{][^]*?[\\]}]\\)?);\\n`).exec(source)[1];
    const written = new Function(`return ${found}`)();
    const words = written instanceof Map ? Object.fromEntries(written) : written;
    const sorted = Object.keys(words).sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
    return `(${term}, Words(${list(sorted.map((word) => `(${text(word)}, ${words[word]})`))}))`;
  });
  const { minRepeatTerm: count, nodeSet } = parser;
  const nodes = nodeSet.types.slice(0, count).map(node);
  const [, tracker] = /^ {2,4}context: (\w+),$/m.exec(source) ?? [];
  const tops = (TOPS[folder] ?? []).map((name) =>
    `\npub const ${snake(name).toUpperCase()}: (u16, u16) = (${spec.topRules[name].join(", ")});\n`);
  const usesTokens = tracker || [...tokenizers, ...specializers].some((item) => item.includes("tokens::"));
  const imports = usesTokens ? "\nuse super::tokens;\n" : "";
  const body = `//! Written by \`compare/grammars.mjs\` from \`${origin}\`. Don't edit it.

use crate::Style::*;
use crate::lezer::spec::*;
${imports}
pub static SPEC: Spec<${tracker ? "tokens::Context" : "()"}> = Spec {
    states: ${table(spec.states)},
    data: ${table(spec.stateData)},
    goto: ${table(spec.goto)},
    tokens: ${table(spec.tokenData)},
    nodes: ${lines(nodes)},
    repeats: ${spec.repeatNodeCount},
    max_term: ${spec.maxTerm},
    tokenizers: ${lines(tokenizers)},
    tracker: ${tracker ? `Some(tokens::${snake(tracker).toUpperCase()})` : "None"},
    top: (${Object.values(spec.topRules)[0].join(", ")}),
    dialects: ${list(Object.entries(spec.dialects ?? {}).map(([name, at]) => `(${text(name)}, ${at})`))},
    dynamic_precedences: ${list(Object.entries(spec.dynamicPrecedences ?? {}).map(([term, value]) => `(${term}, ${value})`))},
    specializers: ${lines(specializers)},
    token_precedence: ${spec.tokenPrec},
};
${tops.join("")}`;
  mkdirSync(path.join(LANGUAGES, folder), { recursive: true });
  writeFileSync(path.join(LANGUAGES, folder, "grammar.rs"), body);
  console.log(folder, body.length);
}

// Markdown is read without tables. Only its kinds of nodes come from the original.
const { parser: markdown } = await load(module("@lezer/markdown"));
const [, ...kinds] = markdown.nodeSet.types.map((type) => type.name.replace("URL", "Url"));
writeFileSync(path.join(LANGUAGES, "markdown/nodes.rs"), `//! Written by \`compare/grammars.mjs\` from \`@lezer/markdown\`. Don't edit it.

use crate::Style::*;
use crate::lezer::spec::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
${kinds.map((name, index) => `    ${name}${index ? "" : " = 1"},\n`).join("")}}

pub static NODES: [Node; ${kinds.length + 1}] = [
${markdown.nodeSet.types.map((type) => `    ${node(type)},\n`).join("")}];
`);
