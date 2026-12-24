// Writes Rust types for the nodes read from Paseo's schemas.

import type { Field, Ir, Node } from "./ir.ts";

const KEYWORDS = new Set(
  ("as async await become box break const continue crate do dyn else enum extern false final fn for gen if impl " +
    "in let loop macro match mod move mut override priv pub ref return self Self static struct super trait true " +
    "try type typeof unsafe unsized use virtual where while yield abstract").split(" "),
);
/** Names the generated file already uses for something else. */
const RESERVED = ["Option", "Vec", "Box", "String", "Value", "Map", "IndexMap", "Number", "True", "False", "Self"];

export function pascal(text: string): string {
  const words = text.replace(/([a-z0-9])([A-Z])/g, "$1 $2").split(/[^A-Za-z0-9]+/).filter(Boolean);
  const name = words.map((word) => word[0].toUpperCase() + word.slice(1)).join("");
  if (name === "") return "Empty";
  return /^[0-9]/.test(name) ? `N${name}` : name;
}

export function snake(text: string): string {
  const name = text
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/([A-Z]+)([A-Z][a-z])/g, "$1_$2")
    .replace(/[^A-Za-z0-9]+/g, "_")
    .toLowerCase();
  const safe = /^[0-9]/.test(name) ? `n${name}` : name;
  if (["self", "super", "crate"].includes(safe)) return `${safe}_`;
  return KEYWORDS.has(safe) ? `r#${safe}` : safe;
}

const quote = (text: string): string => JSON.stringify(text);

export interface NamedIr extends Ir {
  /** Names exported by the original, by node. */
  names: Map<number, string>;
}

export function writeRust(ir: NamedIr): string {
  return new Writer(ir).write();
}

class Writer {
  private readonly ir: NamedIr;
  private readonly taken = new Set(RESERVED);
  private readonly types = new Map<number, string>();
  private readonly queue: (() => string)[] = [];

  constructor(ir: NamedIr) {
    this.ir = ir;
  }

  write(): string {
    // Original names are claimed first, so a made-up name never takes one of them.
    for (const [id, name] of [...this.ir.names].sort((a, b) => a[0] - b[0])) {
      if (this.isNamed(id)) this.types.set(id, this.claim(name));
    }
    const out: string[] = [];
    for (const id of this.types.keys()) this.define(id);
    for (const [name, id] of Object.entries(this.ir.roots)) this.type(id, name);
    while (this.queue.length > 0) out.push(this.queue.shift()!());
    return out.join("\n");
  }

  private node(id: number): Node {
    return this.ir.nodes[id];
  }

  /** Whether a node gets a Rust type of its own. */
  private isNamed(id: number): boolean {
    const node = this.node(id);
    if (node.t === "lit") return node.values.every((value) => typeof value === "string");
    return ["obj", "union", "tagged", "both"].includes(node.t);
  }

  private claim(name: string): string {
    let unique = name;
    for (let i = 2; this.taken.has(unique); i += 1) unique = `${name}${i}`;
    this.taken.add(unique);
    return unique;
  }

  private define(id: number): void {
    const name = this.types.get(id)!;
    this.queue.push(() => this.definition(this.node(id), name));
  }

  private type(id: number, hint: string): string {
    const known = this.types.get(id);
    if (known) return known;
    if (this.isNamed(id)) {
      const name = this.claim(hint);
      this.types.set(id, name);
      this.define(id);
      return name;
    }
    const node = this.node(id);
    switch (node.t) {
      case "str":
        return "String";
      case "num":
        return node.int ? "i64" : "Number";
      case "bool":
        return "bool";
      case "null":
        return "()";
      case "any":
        return "Value";
      case "lit":
        if (node.values.length === 1 && node.values[0] === true) return "True";
        if (node.values.length === 1 && node.values[0] === false) return "False";
        if (node.values.every((value) => typeof value === "number")) return "i64";
        throw new Error(`No Rust type for literal ${JSON.stringify(node.values)} (${hint})`);
      case "arr":
        return `Vec<${this.type(node.item, `${hint}Item`)}>`;
      case "rec":
        return `IndexMap<String, ${this.type(node.value, `${hint}Value`)}>`;
      case "nullable":
        return `Option<${this.type(node.inner, hint)}>`;
      case "opt":
      case "catch":
      case "special":
        return this.type(node.inner, hint);
      default:
        throw new Error(`No Rust type for ${node.t} (${hint})`);
    }
  }

  private definition(node: Node, name: string): string {
    switch (node.t) {
      case "obj":
        return this.struct(name, node.fields, node.rest !== undefined);
      case "both": {
        const left = this.node(node.left);
        const right = this.node(node.right);
        if (left.t !== "obj" || right.t !== "obj") {
          return (
            `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct ${name} {\n` +
            `    #[serde(flatten)]\n    pub main: ${this.type(node.left, `${name}Main`)},\n` +
            `    #[serde(flatten)]\n    pub more: ${this.type(node.right, `${name}More`)},\n}\n`
          );
        }
        const own = new Set(left.fields.map((field) => field.key));
        const fields = [...left.fields, ...right.fields.filter((field) => !own.has(field.key))];
        return this.struct(name, fields, left.rest !== undefined || right.rest !== undefined);
      }
      case "lit":
        return this.stringEnum(name, node.values as string[]);
      case "union":
        return this.plainUnion(name, node.options);
      case "tagged":
        return this.taggedUnion(name, node);
      default:
        throw new Error(`No definition for ${node.t}`);
    }
  }

  private struct(name: string, fields: Field[], open: boolean): string {
    const lines: string[] = [];
    const used = new Set<string>();
    for (const field of fields) {
      if (this.isAbsent(field.node)) continue;
      let rustName = snake(field.key);
      while (used.has(rustName)) rustName += "_";
      used.add(rustName);
      const inner = this.type(field.node, name + pascal(field.key));
      const attributes: string[] = [];
      if (rustName.replace("r#", "") !== field.key) attributes.push(`rename = ${quote(field.key)}`);
      const value = this.defaultOf(field.node);
      if (field.undeclared) lines.push("    /// Paseo sends this field, but its schema does not mention it.");
      if (value !== undefined) lines.push(`    /// Paseo reads a missing value as \`${JSON.stringify(value)}\`.`);
      if (!field.optional) {
        // Missing and null are different, and only null is allowed here.
        if (inner.startsWith("Option<")) attributes.push(`deserialize_with = "crate::wire::required"`);
      } else if (["()", "Value"].includes(inner) || inner.startsWith("Option<")) {
        attributes.push("default", `skip_serializing_if = "Option::is_none"`, `with = "crate::wire::maybe_null"`);
      } else {
        attributes.push("default", `skip_serializing_if = "Option::is_none"`);
      }
      if (attributes.length > 0) lines.push(`    #[serde(${attributes.join(", ")})]`);
      lines.push(`    pub ${rustName}: ${field.optional ? `Option<${inner}>` : inner},`);
    }
    if (open) {
      lines.push("    /// Fields this version does not know, kept as they came.");
      lines.push("    #[serde(flatten)]", `    pub ${used.has("extra") ? "extra_fields" : "extra"}: Map<String, Value>,`);
    }
    return `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct ${name} {\n${lines.join("\n")}\n}\n`;
  }

  /** Whether a field exists only to say that it must be left out. */
  private isAbsent(id: number): boolean {
    const node = this.node(id);
    return node.t === "never" || (node.t === "opt" && this.isAbsent(node.inner));
  }

  private defaultOf(id: number): unknown {
    const node = this.node(id);
    if (node.t === "opt" && node.value !== undefined) return node.value;
    if (node.t === "opt" || node.t === "nullable" || node.t === "catch") return this.defaultOf(node.inner);
    return undefined;
  }

  private variants(values: string[]): string[] {
    const used = new Set<string>(["Self"]);
    return values.map((value) => {
      let name = pascal(value);
      while (used.has(name)) name += "_";
      used.add(name);
      return name;
    });
  }

  private stringEnum(name: string, values: string[]): string {
    const names = this.variants(values);
    const lines = values.map((value, i) => `    #[serde(rename = ${quote(value)})]\n    ${names[i]},`);
    const fallback = values.length === 1 ? ", Default" : "";
    if (fallback) lines[0] = `    #[default]\n${lines[0]}`;
    return (
      `#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize${fallback})]\n` +
      `pub enum ${name} {\n${lines.join("\n")}\n}\n`
    );
  }

  private boxed(id: number, hint: string): string {
    const type = this.type(id, hint);
    const node = this.node(id);
    return node.t === "obj" || node.t === "both" ? `Box<${type}>` : type;
  }

  private plainUnion(name: string, options: number[]): string {
    const labels = this.variants(options.map((id) => this.label(id)));
    const lines = options.map((id, i) => `    ${labels[i]}(${this.boxed(id, name + pascal(labels[i]))}),`);
    return (
      `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\n#[serde(untagged)]\n` +
      `pub enum ${name} {\n${lines.join("\n")}\n}\n`
    );
  }

  private label(id: number): string {
    const node = this.node(id);
    const labels: Partial<Record<Node["t"], string>> = {
      str: "Text", num: "Number", bool: "Bool", null: "Null", any: "Other", arr: "List", rec: "Map",
    };
    if (node.t === "nullable" || node.t === "opt" || node.t === "special") return this.label(node.inner);
    if (node.t === "lit" && node.values.length === 1) return String(node.values[0]);
    if (node.t === "obj") {
      const tag = node.fields.find((field) => {
        const value = this.node(field.node);
        return value.t === "lit" && value.values.length === 1 && typeof value.values[0] === "string";
      });
      if (tag) return String((this.node(tag.node) as Node & { t: "lit" }).values[0]);
    }
    return labels[node.t] ?? "Option";
  }

  private taggedUnion(name: string, node: Node & { t: "tagged" }): string {
    const labels = this.variants(node.options.map((option) => {
      if (typeof option.values[0] !== "boolean") return String(option.values[0]);
      return node.tag === "ok" ? (option.values[0] ? "Ok" : "Error") : `${node.tag} ${option.values[0]}`;
    }));
    const lines = node.options.map((option, i) => {
      const inner = this.boxed(option.node, name + pascal(labels[i]));
      return `        ${labels[i]}(${inner}) = ${option.values.map((value) => JSON.stringify(value)).join(" | ")},`;
    });
    return `crate::wire::tagged_union! {\n    pub enum ${name} by ${quote(node.tag)} {\n${lines.join("\n")}\n    }\n}\n`;
  }
}
