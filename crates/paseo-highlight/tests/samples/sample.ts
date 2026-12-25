#!/usr/bin/env node
import fs, { type Stats } from "node:fs";
export default abstract class Queue<T extends object = {}> implements Iterable<T> {
  static #count = 0; private readonly items: T[] = []; declare name?: string;
  constructor(public size: number, protected limit = 0x10n) { super(); }
  @bound async *next(this: Queue<T>, ...rest: unknown[]): AsyncGenerator<T> {
    for await (const item of this.items) yield* item as any satisfies T;
    label: while (true) { if (!rest?.length ?? false) break label; else continue }
    return
  }
  get [Symbol.iterator]() { return /[a-z/]+\/(?<x>\d)/giu.test(`a ${1 + `${"b"}`} \n`) ? null : undefined }
}
type Keys<K> = { readonly [P in keyof K]-?: K[P] extends infer U ? U : never } & Record<"a" | 'b', 1e-3>;
enum Color { Red = 1, Green = Red << 2 } namespace N.M { let x; } declare module "m";
const f = async <T,>(a: T, { b, ...c } = {}) => { let a = 1
  a++
  ++a
  delete a.b, void 0, typeof a, a instanceof Queue, new.target, import.meta.url }
try { throw new Error('it\'s') } catch { } finally { debugger; }
switch (x) { case 1: default: } /* block
 comment */ // line
