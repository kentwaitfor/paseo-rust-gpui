// Makes messages for every kind in the protocol, and damages them in small ways.

import type { Ir, Json, Node } from "./ir.ts";

/** A small repeatable random source, so a failure can be run again from its seed. */
export function randomFrom(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Text that fits each pattern in the protocol. A new pattern fails loudly until added here. */
const PATTERN_SAMPLES = [
  "0f8fad5b-d9cb-469f-a165-70867728950e",
  "2026-12-23T20:00:00.000Z",
  "2026-12-23T20:00:00+00:00",
  "@e12",
  "#a1b2c3",
  "3000-3010",
  "0123456789abcdef0123456789abcdef01234567",
  "owner/plugin-name",
  "plugin-name",
  "wks_0123456789abcdef",
];
const TEXTS = ["", "a", "hello world", " padded ", "naïve 😀", "half \ud83d", "line\nbreak \\ \"quoted\"", "0"];
const NUMBERS = [0, 1, 2, 42, 0.5, -1, -2.25, 1e21, 1700000000000, 9007199254740991, 65535];

export class Sampler {
  private readonly ir: Ir;
  readonly random: () => number;

  constructor(ir: Ir, seed: number) {
    this.ir = ir;
    this.random = randomFrom(seed);
  }

  pick<T>(items: readonly T[]): T {
    return items[Math.floor(this.random() * items.length)];
  }

  /** A valid value for a node. Deep values leave out what they can. */
  value(id: number, depth = 0): Json {
    const node = this.ir.nodes[id];
    const chance = depth > 9 ? 0 : 0.6;
    switch (node.t) {
      case "str":
        return this.text(node);
      case "num":
        return this.number(node);
      case "bool":
        return this.random() < 0.5;
      case "null":
      case "never":
        return null;
      case "any":
        return this.pick<Json>([null, true, 1.5, "x", [1, "a"], { a: { b: null } }]);
      case "lit":
        return this.pick(node.values);
      case "arr": {
        const count = Math.max(node.min ?? 0, this.random() < chance ? Math.ceil(this.random() * 3) : 0);
        return Array.from({ length: count }, () => this.value(node.item, depth + 1));
      }
      case "obj":
        return this.object(node, depth, chance);
      case "rec":
        return this.random() < chance
          ? {
              [String(this.value(node.key))]: this.value(node.value, depth + 1),
              [String(this.value(node.key))]: this.value(node.value, depth + 1),
            }
          : {};
      case "nullable":
        return this.random() < chance ? this.value(node.inner, depth) : null;
      case "opt":
      case "catch":
      case "special":
        if (node.t === "special" && node.name === "known_commands") return ["browser_snapshot", ...(node.values ?? []).slice(0, 2)];
        return this.value(node.inner, depth);
      case "union":
        return this.value(this.pick(depth > 9 ? node.options.slice(0, 1) : node.options), depth);
      case "tagged":
        return this.value(this.pick(node.options).node, depth);
      case "both":
        return { ...(this.value(node.left, depth) as object), ...(this.value(node.right, depth) as object) };
    }
  }

  private object(node: Node & { t: "obj" }, depth: number, chance: number): Json {
    const object: { [key: string]: Json } = {};
    for (const field of node.fields) {
      if (this.isAbsent(field.node) || field.undeclared) continue;
      if (field.optional && this.random() >= chance) continue;
      object[field.key] = this.value(field.node, depth + 1);
    }
    if (node.rest !== undefined && this.random() < 0.3) object.fromTheFuture = { a: 1 };
    if (node.refine === "text_or_url") return { ...object, text: "x", url: "" };
    if (node.refine?.includes("range_or_script")) object.range = "3000-3010";
    return object;
  }

  private isAbsent(id: number): boolean {
    const node = this.ir.nodes[id];
    return node.t === "never" || (node.t === "opt" && this.isAbsent(node.inner));
  }

  private text(node: Node & { t: "str" }): string {
    if (node.date) return "2026-12-23T20:00:00.000Z";
    if (node.url) return "https://example.com/a?b=c";
    if (node.re) {
      const fits = PATTERN_SAMPLES.filter((text) => node.re!.every(([re, flags]) => new RegExp(re, flags).test(text)));
      if (fits.length === 0) throw new Error(`Add a sample for ${JSON.stringify(node.re)}`);
      return this.pick(fits);
    }
    const fits = TEXTS.filter((text) => {
      const length = (node.trim ? text.trim() : text).length;
      return length >= (node.min ?? 0) && length <= (node.max ?? Infinity);
    });
    return fits.length > 0 ? this.pick(fits) : "x".repeat(node.min ?? 0);
  }

  private number(node: Node & { t: "num" }): number {
    const fits = NUMBERS.filter(
      (number) =>
        (!node.int || Number.isSafeInteger(number)) &&
        number >= (node.min ?? -Infinity) && number <= (node.max ?? Infinity) &&
        number > (node.above ?? -Infinity) && number < (node.below ?? Infinity),
    );
    return fits.length > 0 ? this.pick(fits) : (node.min ?? node.max ?? 1);
  }

  /** Changes one random place in a copy of a message. */
  damage(message: Json): Json {
    const copy = structuredClone(message);
    const places: { parent: any; key: string | number }[] = [];
    const walk = (value: any): void => {
      if (value === null || typeof value !== "object") return;
      const keys: (string | number)[] = Array.isArray(value) ? [...value.keys()] : Object.keys(value);
      for (const key of keys) {
        places.push({ parent: value, key });
        walk(value[key]);
      }
    };
    walk(copy);
    if (places.length === 0) return copy;
    const { parent, key }: { parent: any; key: any } = this.pick(places);
    const roll = this.random();
    if (roll < 0.2) {
      if (Array.isArray(parent)) parent.splice(key as number, 1);
      else delete parent[key];
    } else if (roll < 0.3) {
      if (Array.isArray(parent)) parent.push(structuredClone(parent[key]), "from-the-future");
      else parent.fromTheFuture = [1];
    } else {
      parent[key] = this.pick<Json>([
        null, true, false, 0, -1, 1.5, 7, "", "  ", "from-the-future", "x".repeat(2000), [], {},
        { type: "from-the-future" }, { kind: "from-the-future" }, ["from-the-future"], "https://example.com",
      ]);
    }
    return copy;
  }
}
