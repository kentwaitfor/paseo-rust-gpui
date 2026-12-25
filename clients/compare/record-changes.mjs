// Sends random revisions of changed files to the original client, and writes down the bytes and what it made of them.
// The Rust client has to make the same: see paseo-changes/tests/original.rs.
//
//   node record-changes.mjs <Paseo's source, at the version of the port> <file> [--stories 150] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "150" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { buildDiffTree, compressSingleChildChains, flattenDiffTree, collectDirPaths } from "@/git/diff-tree";
  export { orderCheckoutDiffFiles } from "@/git/diff-order";
  export { diffEntryHeaders } from "@/git/diff-snapshot";
  export { DIFF_HIGHLIGHT_STYLES, encodeDiffFrame, decodeDiffFrame } from "@getpaseo/protocol/binary-frames/diff";
  export { DiffStream } from "${source}/packages/client/src/diff/stream";
`);

const NAMES = ["a", "b", "B", "src", "Src", "lib", "é", "a.ts", "a-b", "_x", ".env", "README.md", "\uE000", "😀", "z z"];
const TEXTS = ["", "let a = 1;", "é", "😀é😀", "\uFEFFvalue", "\tindent", "a".repeat(200), "漢字"];

function story(seed) {
  const random = randomFrom(seed);
  const below = (most) => Math.floor(random() * most);
  const pick = (list) => list[below(list.length)];
  const randomPath = () => Array.from({ length: 1 + below(4) }, () => pick(NAMES)).join("/");
  const line = () => {
    const content = pick(TEXTS);
    const made = { type: pick(["context", "add", "remove", "header"]), content };
    if (random() < 0.4) return made;
    made.runs = [];
    for (let left = content.length; left > 0;) {
      // Not inside a character, because Rust has no halves of them.
      let length = 1 + below(left);
      const next = content.charCodeAt(content.length - left + length);
      if (next >= 0xdc00 && next < 0xe000) length += 1;
      made.runs.push({ style: pick(app.DIFF_HIGHLIGHT_STYLES), length });
      left -= length;
    }
    return made;
  };
  const hunks = () => Array.from({ length: below(3) }, () => ({
    oldStart: below(300), oldCount: below(9), newStart: below(20000), newCount: below(9), lines: Array.from({ length: below(6) }, line),
  }));

  let told;
  const stream = new app.DiffStream((state) => { told = state; });
  const frames = [];
  const send = (frame, damage) => {
    let bytes = app.encodeDiffFrame({ slot: 7, ...frame });
    if (damage) bytes = damage(bytes);
    told = undefined;
    let error;
    try {
      stream.receive(app.decodeDiffFrame(bytes));
    } catch (thrown) {
      error = thrown.message;
    }
    frames.push({ bytes: Buffer.from(bytes).toString("hex"), told: show(structuredClone(told)), error });
    return error === undefined;
  };
  const show = (state) => {
    if (!state) return undefined;
    if (state.phase === "error") return { error: state.error };
    const files = state.phase === "loading" ? app.diffEntryHeaders(state.entries) : state.files;
    // An empty line can have colors that show nothing.
    const lines = files.flatMap((one) => (one.hunks ?? []).flatMap((hunk) => hunk.lines));
    for (const one of lines) if (one.tokens?.length === 0) delete one.tokens;
    return { loading: state.phase === "loading", files, tooLarge: state.diffTooLarge };
  };

  let known = 0;
  let had = new Set();
  let files = [];
  for (let revision = 1 + below(200), turn = 0; turn < 4; turn++, revision += 1 + below(3)) {
    const wrong = (chance = 0.03) => random() < chance;
    if (wrong(0.2)) files = [];
    files = files.filter(() => random() < 0.9);
    while (files.length < 8 && random() < 0.8) {
      const path = randomPath();
      if (wrong() || !files.some((one) => one.path === path)) files.push({ path });
    }
    const base = wrong() ? 12345 : random() < 0.8 ? known : 0;
    const entries = files.map(({ path }) => {
      const content = random() < 0.15 ? "binary" : "text";
      const inherits = base === known && base !== 0 && had.has(path) && random() < 0.6;
      return {
        path, oldPath: random() < 0.2 ? randomPath() : null, change: pick(["added", "modified", "deleted", "renamed"]), content,
        additions: below(400), deletions: below(9), body: content === "text" && !inherits,
      };
    });
    const omitted = entries.filter((entry) => entry.content === "text" && random() < 0.1);
    if (!send({ opcode: 0x40, revision, baseRevision: base, baseSha: "a", headSha: "", mergeBaseSha: "b", entries })) break;
    const bodies = entries.filter((entry) => !omitted.includes(entry) && entry.body !== wrong(0.01));
    let ok = true;
    while (ok && bodies.length > 0) {
      const some = bodies.splice(0, 1 + below(3)).map(({ path }) => ({ path, hunks: hunks() }));
      if (wrong(0.01)) some.push(some[0]);
      const cut = wrong(0.01) && ((bytes) => bytes.slice(0, below(bytes.length)));
      ok = send({ opcode: 0x41, revision: wrong() ? revision + 9 : revision, files: some }, cut);
    }
    if (!ok) break;
    const error = random() < 0.08 ? { code: "REF_NOT_FOUND", message: "fatal: bad revision" } : null;
    const paths = omitted.map((entry) => entry.path);
    if (wrong(0.01)) paths.push("elsewhere");
    if (!send({ opcode: 0x42, revision, diffTooLarge: random() < 0.1, omitted: paths, error })) break;
    known = error ? 0 : revision;
    had = error ? new Set() : new Set(entries.map((entry) => entry.path));
  }

  // Any files, whatever became of the story.
  const paths = [...new Set(Array.from({ length: below(14) }, randomPath))];
  const counted = paths.map((path) => ({ path, additions: below(9), deletions: below(9), hunks: [], isNew: false, isDeleted: false }));
  const tree = app.compressSingleChildChains(app.buildDiffTree(counted));
  const folders = app.collectDirPaths(tree);
  const closed = folders.filter(() => random() < 0.3);
  const rows = app.flattenDiffTree(tree, new Set(closed)).map((row) => (row.kind === "folder" ? row : { index: row.fileIndex, depth: row.depth }));
  return {
    frames,
    tree: { files: counted.map(({ path, additions, deletions }) => [path, additions, deletions]), folders, closed, rows },
    order: app.orderCheckoutDiffFiles(counted).map((one) => one.path),
  };
}

const stories = Array.from({ length: Number(values.stories) }, (_, index) => story(Number(values.seed) * 1_000_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} stories`);
