import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { arrived, COPIES, faultsIn, finder, fits, LIST, lookUp, MAP, readCopies, readList, readMap, writeList } from "./upstream-map.mjs";

const ID = "0123456789abcdef0123456789abcdef01234567";
const map = `## App

### Chat
paseo app/chat/
paseo app/hooks/use-chat*
ours  clients/chat*

### Usage
note Comes later.
paseo app/chat/usage.ts
ours  clients/usage/

## Left out

### Website
paseo site/

## Only ours

### Rules
ours  README.md
`;
const paseo = ["app/chat/a.ts", "app/chat/deep/b.ts", "app/chat/usage.ts", "app/hooks/use-chat.ts", "site/a.md", "site/b/c.md"];
const ours = ["README.md", "clients/chat/src/lib.rs", "clients/chat-view/src/lib.rs", "clients/usage/src/lib.rs"];
const copies = `ours\tpaseo\tid\thow\nclients/usage/src/lib.rs\tapp/chat/usage.ts\t${ID}\twhole\n`;
const good = { map, list: writeList(paseo, readMap(map).parts), copies, ours };
const faults = (changes) => faultsIn({ ...good, ...changes });

/** Expects one fault, and gives it back. */
function only(changes) {
  const found = faults(changes);
  assert.equal(found.length, 1, found.join("\n"));
  return found[0];
}

test("a complete map has no faults", () => {
  assert.deepEqual(faults({}), []);
});

test("the map in this repository can be read, and its list holds the ported parts file by file", () => {
  const read = (file) => readFileSync(path.resolve(import.meta.dirname, "..", file), "utf8");
  const { parts, faults: wrong } = readMap(read(MAP));
  assert.deepEqual(wrong, []);
  const { files, folders } = readList(read(LIST));
  assert.ok(files.includes("packages/server/src/server/session.ts"));
  assert.ok(folders.includes("packages/website/"));
  assert.ok(readCopies(read(COPIES)).length > 0);

  // Places where a name misleads, so that a wider rule once took them.
  const part = (file) => finder(parts, "paseo").find(file)?.part.title;
  for (const [file, title] of [
    ["packages/react-native-enriched-markdown/src/index.ts", "Markdown"],
    ["packages/react-native-enriched-markdown/lib/module/web/index.js", "Markdown"],
    ["packages/react-native-enriched-markdown/ios/input/a.mm", "React Native and Electron"],
    ["plugins/antigravity-provider/server/provider.ts", "ACP and Antigravity"],
    ["plugins/antigravity-provider/server/usage.ts", "Usage of accounts"],
    ["packages/app/src/types/stream.ts", "Chat"],
    ["packages/app/src/i18n/resources/en.ts", "Languages"],
    ["packages/app/src/subagents/provider-store.ts", "Client connection and sync"],
    ["packages/app/src/desktop/browser/automation/handler.ts", "Browser tools for agents"],
    ["packages/server/src/server/agent/providers/opencode/v2/agent.ts", "OpenCode"],
    ["packages/server/src/server/agent/providers/opencode-agent.ts", "OpenCode 1"],
  ]) assert.equal(part(file), title, file);
  // Nothing takes in what is new in the mixed folders.
  for (const folder of ["server/src/server/", "server/src/server/agent/", "server/src/utils/", "app/src/", "app/src/components/", "app/src/hooks/", "app/src/utils/", "desktop/src/"]) {
    assert.equal(part(`packages/${folder}zebra.ts`), undefined, folder);
  }
});

test("a rule is a file, a folder or the start of a name", () => {
  assert.ok(fits("a/b.ts", "a/b.ts") && !fits("a/b.ts", "a/b.tsx"));
  assert.ok(fits("a/", "a/b/c.ts") && !fits("a/", "ab/c.ts"));
  assert.ok(fits("a/b*", "a/b.ts") && fits("a/b*", "a/b/c.ts") && !fits("a/b*", "a/c.ts"));
});

test("the longest rule decides, in whatever order the rules stand", () => {
  const rules = ["paseo a/", "paseo a/b*", "paseo a/b.ts"];
  for (const order of [rules, rules.toReversed()]) {
    const { parts } = readMap(`## App\n${order.map((rule) => `### ${rule}\n${rule}`).join("\n")}`);
    const title = (file) => finder(parts, "paseo").find(file).part.title;
    assert.equal(title("a/x.ts"), "paseo a/");
    assert.equal(title("a/bc.ts"), "paseo a/b*");
    assert.equal(title("a/b.ts"), "paseo a/b.ts");
  }
  const { parts } = readMap("## App\n### Start\npaseo a.ts*\n### Whole\npaseo a.ts\n");
  assert.equal(finder(parts, "paseo").find("a.ts").part.title, "Whole");
});

test("lines that say nothing clear are faults", () => {
  const wrong = (text) => readMap(text).faults.length;
  assert.equal(wrong("## Somewhere\n"), 1);
  assert.equal(wrong("ours a/\n"), 1);
  assert.equal(wrong("## App\nours a/\n"), 1);
  assert.equal(wrong("## App\n### A\ntheirs a/\n"), 1);
  assert.equal(wrong("## App\n### A\n### A\n"), 1);
  assert.equal(wrong("## App\n### A\nours a/\n### B\nours a/\n"), 1);
  for (const rule of ["a/*", "*", "a*b", "*.ts"]) assert.equal(wrong(`## App\n### A\nours ${rule}\n`), 1, rule);
});

test("a new folder of ours without a part is one fault, with the line to add", () => {
  const fault = only({ ours: [...ours, "clients/usage-view/Cargo.toml", "clients/usage-view/src/lib.rs"] });
  assert.match(fault, /^clients\/usage-view\/ belongs to no part \(2 files\)/);
  assert.match(fault, /\n {4}ours clients\/usage-view\/\n/);
  assert.match(fault, /"### Usage"/);
  assert.match(fault, /docs\/upstream\/map\.txt/);
});

test("the line that a fault suggests mends it", () => {
  const more = [...ours, "clients/usage-view/src/lib.rs", "clients/new.rs"];
  const lines = faults({ ours: more }).map((fault) => /^ {4}(.+)$/m.exec(fault)[1]);
  assert.deepEqual(lines, ["ours clients/usage-view/", "ours clients/new.rs"]);
  assert.deepEqual(faults({ ours: more, map: `${map}${lines.join("\n")}\n` }), []);
});

test("a new file in a folder that has a part needs nothing", () => {
  assert.deepEqual(faults({ ours: [...ours, "clients/chat/src/new.rs"] }), []);
});

test("a file of Paseo without a part is a fault", () => {
  const list = `${good.list}app/hooks/\n use-other.ts\n`;
  assert.match(only({ list }), /^Paseo's app\/hooks\/use-other\.ts belongs to no part/);
});

test("a path of ours that is gone is a fault", () => {
  assert.match(only({ ours: ours.filter((file) => file !== "README.md") }), /map\.txt:\d+: "ours README\.md" fits no file here/);
});

test("a rule for Paseo that fits nothing is a fault, and so is one that others cover", () => {
  assert.match(only({ map: map.replace("paseo site/", "paseo site/\npaseo old/") }), /:\d+: "paseo old\/" fits no file/);
  const covered = map.replace("paseo app/hooks/use-chat*", "paseo app/hooks/use-chat*\npaseo app/hooks/");
  assert.match(only({ map: covered }), /"paseo app\/hooks\/" decides about no file/);
});

test("folders that are left out are one line in the list, and the others are not", () => {
  const { files, folders } = readList(good.list);
  assert.deepEqual([files.sort(), folders], [paseo.slice(0, 4), ["site/"]]);
  assert.match(good.list, /^site\/ 2$/m);
  const root = writeList(["LICENSE", "site/a.md"], readMap("## Left out\n### A\npaseo LICENSE\npaseo site/\n").parts);
  assert.deepEqual(readList(root), { files: ["LICENSE"], folders: ["site/"] });
});

test("names with @ come back from the list as they were, but do not stand in it", () => {
  const { parts } = readMap("## App\n### A\npaseo a/\n");
  const files = ["a/%40.png", "a/icon@2x.png"];
  const list = writeList(files, parts);
  assert.ok(!list.includes("@"));
  assert.deepEqual(readList(list).files, files);
});

test("a folder is written out if a part inside of it is not left out", () => {
  const { parts } = readMap(map.replace("### Usage", "### Usage\npaseo site/b/"));
  assert.deepEqual(readList(writeList(paseo, parts)).folders, []);
});

test("the list has to be made again when a folder in it is not left out any more", () => {
  const moved = map.replace("paseo site/\n", "").replace("paseo app/chat/\n", "paseo app/chat/\npaseo site/\n");
  assert.match(only({ map: moved }), /site\/ is one line, but it is not left out any more/);
  assert.match(only({ map: map.replace("### Usage", "### Usage\npaseo site/b/") }), /make the list again/);
});

test("copies name files that are there, on both sides", () => {
  const row = (...cells) => only({ copies: `ours\tpaseo\tid\thow\n${cells.join("\t")}\n` });
  assert.match(row("clients/gone.rs", "app/chat/a.ts", ID, "part"), /exact-copies\.tsv:2: clients\/gone\.rs is not here/);
  assert.match(row("README.md", "app/gone.ts", ID, "part"), /app\/gone\.ts is not in/);
  assert.match(row("README.md", "app/chat/a.ts", "main", "part"), /not the ID/);
  assert.match(row("README.md", "app/chat/a.ts", ID, "maybe"), /the last column/);
});

test("looking up a path gives the part, its notes, our folders and the copies", () => {
  const { parts } = readMap(map);
  const text = lookUp("app/chat/usage.ts", parts, readCopies(copies));
  for (const word of ["App: Usage", "Comes later.", "clients/usage/", "Copied unchanged: clients/usage/src/lib.rs"]) assert.ok(text.includes(word), word);
  assert.match(lookUp("app/new.ts", parts), /No part/);
});

test("a line for what is still to come may fit nothing, and is no fault once it fits", () => {
  const waiting = map.replace("ours  clients/chat*", "ours  clients/chat*\ncoming clients/sheets/");
  assert.deepEqual(faults({ map: waiting }), []);
  assert.deepEqual(arrived(waiting, ours), []);
  const later = [...ours, "clients/sheets/src/lib.rs"];
  assert.deepEqual(faults({ map: waiting, ours: later }), []);
  assert.deepEqual(arrived(waiting, later).map(({ rule }) => rule), ["clients/sheets/"]);
  const { parts } = readMap(waiting);
  assert.equal(finder(parts, "ours").find("clients/sheets/src/lib.rs").part.title, "Chat");
  assert.match(lookUp("app/chat/a.ts", parts), /clients\/sheets\/ \(coming\)/);
});

test("the same line without the mark fails while it fits nothing", () => {
  assert.match(only({ map: map.replace("ours  clients/chat*", "ours  clients/chat*\nours  clients/sheets/") }), /fits no file here/);
});

test("nothing of Paseo's can be marked as still to come", () => {
  const found = faults({ map: map.replace("paseo app/chat/usage.ts", "coming app/chat/usage.ts"), list: "app/new/\n a.ts\n" });
  assert.ok(found.some((fault) => /Paseo's app\/new\/ belongs to no part/.test(fault)));
  assert.match(only({ map: map.replace("paseo app/chat/usage.ts", "paseo app/chat/usage.ts\npaseo coming app/later/") }), /fits no file in/);
});

test("a line can't be there both with and without the mark", () => {
  assert.match(only({ map: map.replace("ours  clients/chat*", "ours  clients/chat*\ncoming clients/chat*") }), /is there twice/);
});
