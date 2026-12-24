// Turns Paseo's zod schemas into a flat list of plain nodes. The Rust types are generated from
// this list, and the Rust crate also ships it to check messages by the same rules as the original.

import { z } from "zod";

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

export type Node =
  /** `date` marks text that the original reads with `new Date()`. */
  | { t: "str"; date?: true; min?: number; max?: number; trim?: true; re?: [string, string][]; url?: true; refine?: string }
  | { t: "num"; int?: true; min?: number; max?: number; above?: number; below?: number }
  | { t: "bool" }
  | { t: "null" }
  | { t: "any" }
  /** Accepts nothing. A field of this kind has to be left out. */
  | { t: "never" }
  | { t: "lit"; values: (string | number | boolean | null)[] }
  | { t: "arr"; item: number; min?: number; max?: number }
  | { t: "obj"; fields: Field[]; rest?: number; strict?: true; refine?: string }
  | { t: "rec"; key: number; value: number }
  | { t: "nullable"; inner: number }
  /** A default or optional wrapper. `value` is what the original fills in when it is missing. */
  | { t: "opt"; inner: number; value?: Json }
  | { t: "union"; options: number[] }
  | { t: "tagged"; tag: string; options: { node: number; values: (string | boolean)[] }[] }
  | { t: "both"; left: number; right: number }
  /** Replaces a value that fails with `value`, or drops it when there is no `value`. */
  | { t: "catch"; inner: number; value?: Json }
  /** A transform written by hand in the Rust crate. */
  | { t: "special"; name: SpecialName; inner: number; values?: string[] };

export interface Field {
  key: string;
  node: number;
  optional?: true;
  /** Sent by the original's daemon although its schema leaves the field out. */
  undeclared?: true;
}

/**
 * - `skip_invalid`: a list that drops every invalid item, and is empty when it is not a list.
 * - `known_commands`: a list that keeps the first of each known command and needs at least one.
 * - `timeline_item` and `timeline_error`: objects whose unknown `kind` is replaced by a known one.
 */
export type SpecialName = "skip_invalid" | "known_commands" | "timeline_item" | "timeline_error";

/** Schemas and values that the original's transforms close over, so zod cannot show them. */
export interface TransformInputs {
  attachment: z.core.$ZodType;
  browserCommands: string[];
}

export interface Ir {
  nodes: Node[];
  roots: Record<string, number>;
}

type AnyDef = Record<string, any>;
type Schema = z.core.$ZodType;

const defOf = (schema: Schema): AnyDef => schema._zod.def as AnyDef;

/** The refinements in the original are functions, so each is recognized by its source. */
const REFINEMENTS: [name: string, marker: string][] = [
  ["text_or_url", "Number(Boolean(args.text)) + Number(Boolean(args.url)) === 1"],
  ["range_or_script", "value.range !== undefined || value.portScript !== undefined"],
  ["tcp_port_range", "TCP_PORT_RANGE_PATTERN.exec(value.range)"],
  ["not_known_open_type", "!KNOWN_PLUGIN_NOTIFICATION_OPEN_TYPES.has(value)"],
  ["http_url", 'protocol === "http:" || protocol === "https:"'],
];

function refinementName(fn: unknown, path: string): string {
  const source = String(fn);
  const match = REFINEMENTS.find(([, marker]) => source.includes(marker));
  if (!match) throw new Error(`Unknown refinement at ${path}. Add it to the crate:\n${source}`);
  return match[0];
}

/** Whether an object may leave this field out. Asking zod avoids restating its rules. */
function mayBeMissing(schema: Schema): boolean {
  return z.safeParse(new z.ZodObject({ type: "object", shape: { key: schema } } as never), {}).success;
}

/** Transforms that only fill in or drop fields after checking leave the wire format alone. */
function isOutputOnly(def: AnyDef): boolean {
  const after = defOf(def.out);
  if (after.type !== "transform") return false;
  const source = String(after.transform);
  return (
    /=> \(\{\s*\.\.\.(value|workspace|attachment|payload),/.test(source) ||
    /^\(value\) => value \?\? null$/.test(source)
  );
}

export class IrBuilder {
  readonly nodes: Node[] = [];
  /** Where each node was first met, and the schema it came from, for naming. */
  readonly schemas: Schema[] = [];
  private readonly ids = new Map<Schema, number>();
  private readonly inputs: TransformInputs;

  constructor(inputs: TransformInputs) {
    this.inputs = inputs;
  }

  add(schema: Schema, path: string): number {
    const known = this.ids.get(schema);
    if (known !== undefined) return known;
    const def = defOf(schema);
    // Nodes that add nothing on the wire share their inner node.
    if (def.type === "lazy") {
      return this.add(def.getter(), path);
    }
    if (def.type === "pipe" && isOutputOnly(def)) {
      const inner = this.add(def.in, path);
      this.ids.set(schema, inner);
      return inner;
    }
    const id = this.nodes.length;
    this.ids.set(schema, id);
    this.nodes.push({ t: "any" });
    this.schemas.push(schema);
    this.nodes[id] = this.convert(schema, def, path);
    return id;
  }

  private convert(schema: Schema, def: AnyDef, path: string): Node {
    const checks: AnyDef[] = (def.checks ?? []).map((check: Schema) => check._zod.def as AnyDef);
    const refines = checks.filter((check) => check.check === "custom");
    if (refines.length > 0 && def.type !== "string" && def.type !== "object") {
      throw new Error(`Unexpected refinement on ${def.type} at ${path}`);
    }
    const refine = refines.length
      ? { refine: refines.map((check) => refinementName(check.fn, path)).join(" ") }
      : {};
    switch (def.type) {
      case "string":
        return { ...this.string(def, checks, path), ...refine };
      case "number":
        return this.number(def, checks, path);
      case "boolean":
        return { t: "bool" };
      case "null":
        return { t: "null" };
      case "unknown":
      case "any":
        return { t: "any" };
      case "never":
      case "undefined":
        return { t: "never" };
      // The one date in the protocol is read with `new Date()`. The daemon sends ISO text.
      case "date":
        return { t: "str", date: true };
      case "literal":
        return { t: "lit", values: def.values };
      case "enum":
        return { t: "lit", values: Object.values(def.entries) as string[] };
      case "array": {
        const node: Node = { t: "arr", item: this.add(def.element, `${path}[]`) };
        for (const check of checks) {
          if (check.check === "min_length") node.min = check.minimum;
          else if (check.check === "max_length") node.max = check.maximum;
          else throw new Error(`Unexpected array check ${check.check} at ${path}`);
        }
        return node;
      }
      case "object": {
        const fields = Object.entries(def.shape as Record<string, Schema>).map(([key, value]): Field => ({
          key,
          node: this.add(value, `${path}.${key}`),
          ...(mayBeMissing(value) ? { optional: true as const } : {}),
        }));
        const node: Node = { t: "obj", fields, ...refine };
        if (def.catchall) {
          if (defOf(def.catchall).type === "never") node.strict = true;
          else node.rest = this.add(def.catchall, `${path}.*`);
        }
        return node;
      }
      case "record": {
        const key = defOf(def.keyType);
        if (key.type !== "string") throw new Error(`Unexpected record key ${key.type} at ${path}`);
        return {
          t: "rec",
          key: this.add(def.keyType, `${path}{key}`),
          value: this.add(def.valueType, `${path}{}`),
        };
      }
      case "nullable":
        return { t: "nullable", inner: this.add(def.innerType, path) };
      case "optional":
        return { t: "opt", inner: this.add(def.innerType, path) };
      case "default":
      case "prefault":
        return { t: "opt", inner: this.add(def.innerType, path), value: def.defaultValue as Json };
      case "catch": {
        const value = def.catchValue({ issues: [], error: { issues: [] }, input: undefined });
        const node: Node = { t: "catch", inner: this.add(def.innerType, path) };
        return value === undefined ? node : { ...node, value };
      }
      case "union": {
        const options = def.options as Schema[];
        if (!def.discriminator) {
          return { t: "union", options: options.map((option, i) => this.add(option, `${path}|${i}`)) };
        }
        return {
          t: "tagged",
          tag: def.discriminator,
          options: options.map((option, i) => ({
            node: this.add(option, `${path}|${i}`),
            values: [...(option._zod.propValues?.[def.discriminator] ?? [])] as (string | boolean)[],
          })),
        };
      }
      case "intersection":
        return { t: "both", left: this.add(def.left, path), right: this.add(def.right, path) };
      case "pipe":
        return this.pipe(def, path);
      default:
        throw new Error(`Unsupported schema ${def.type} at ${path}`);
    }
  }

  private string(def: AnyDef, checks: AnyDef[], path: string): Node & { t: "str" } {
    const node: Node & { t: "str" } = { t: "str" };
    const formats = def.format ? [def, ...checks] : checks;
    for (const check of formats) {
      switch (check.check) {
        case "min_length":
          node.min = check.minimum;
          break;
        case "max_length":
          node.max = check.maximum;
          break;
        case "custom":
          break;
        case "overwrite":
          if (check.tx("  a ") !== "a") throw new Error(`Unexpected overwrite at ${path}`);
          node.trim = true;
          break;
        case "string_format":
          if (check.format === "url") node.url = true;
          else if (check.pattern instanceof RegExp) {
            (node.re ??= []).push([check.pattern.source, check.pattern.flags]);
          } else throw new Error(`Unexpected string format ${check.format} at ${path}`);
          break;
        default:
          throw new Error(`Unexpected string check ${check.check} at ${path}`);
      }
    }
    return node;
  }

  private number(def: AnyDef, checks: AnyDef[], path: string): Node {
    const node: Node & { t: "num" } = { t: "num" };
    for (const check of def.format ? [def, ...checks] : checks) {
      if (check.check === "number_format" && check.format === "safeint") node.int = true;
      else if (check.check === "greater_than") node[check.inclusive ? "min" : "above"] = check.value;
      else if (check.check === "less_than") node[check.inclusive ? "max" : "below"] = check.value;
      else throw new Error(`Unexpected number check ${check.check} at ${path}`);
    }
    return node;
  }

  private pipe(def: AnyDef, path: string): Node {
    const before = defOf(def.in);
    const after = defOf(def.out);
    if (before.type === "transform") {
      const source = String(before.transform);
      const name: SpecialName | undefined = source.includes('kind: "comment"')
        ? "timeline_item"
        : source.includes('kind: "unknown"')
          ? "timeline_error"
          : undefined;
      if (!name) throw new Error(`Unknown preprocess at ${path}:\n${source}`);
      return { t: "special", name, inner: this.add(def.out, path) };
    }
    if (after.type !== "transform") throw new Error(`Unexpected pipe at ${path}`);
    const source = String(after.transform);
    if (source.includes("AgentAttachmentSchema.safeParse(item)")) {
      const list = this.nodes.length;
      this.nodes.push({ t: "any" });
      this.schemas.push(def.in);
      this.nodes[list] = { t: "arr", item: this.add(this.inputs.attachment, `${path}[]`) };
      return { t: "special", name: "skip_invalid", inner: list };
    }
    if (source.includes("isKnownBrowserAutomationCommandName")) {
      const inner = this.add(def.in, path);
      return { t: "special", name: "known_commands", inner, values: this.inputs.browserCommands };
    }
    throw new Error(`Unknown transform at ${path}:\n${source}`);
  }
}
