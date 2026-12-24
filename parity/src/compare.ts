import { isObject, type Json } from "./frames.ts";
import type { Normalized } from "./normalize.ts";

export interface Difference {
  where: string;
  wanted: Json | undefined;
  got: Json | undefined;
}

export function compare(wanted: Normalized, got: Normalized): Difference[] {
  const differences: Difference[] = [];
  const add = (where: string, a: Json | undefined, b: Json | undefined) =>
    differences.push({ where, wanted: a, got: b });

  const walk = (where: string, a: Json | undefined, b: Json | undefined): void => {
    if (Array.isArray(a) && Array.isArray(b)) {
      for (let i = 0; i < Math.max(a.length, b.length); i++) walk(`${where}[${i}]`, a[i], b[i]);
    } else if (isObject(a) && isObject(b)) {
      // A missing field and a null field are different things on the wire.
      for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
        walk(where ? `${where}.${key}` : key, a[key] as Json, b[key] as Json);
      }
    } else if (a !== b) {
      add(where, a, b);
    }
  };
  walk("", wanted as unknown as Json, got as unknown as Json);
  return differences;
}

export function describe(differences: Difference[], limit = 20): string {
  const show = (value: Json | undefined) =>
    value === undefined ? "(missing)" : JSON.stringify(value).slice(0, 200);
  const lines = differences
    .slice(0, limit)
    .map(({ where, wanted, got }) => `${where}\n  original: ${show(wanted)}\n  found:    ${show(got)}`);
  const rest = differences.length - limit;
  return [...lines, ...(rest > 0 ? [`and ${rest} more`] : [])].join("\n");
}
