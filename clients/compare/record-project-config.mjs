// Writes down how the original app reads random `paseo.json` files into its form, and what it writes
// after somebody changed the form, for the tests of paseo-settings. That code is in no package, so
// this needs a clone of https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-project-config.mjs <clone> [--stories 300] [--seed 1] > ../paseo-settings/tests/original-project-config.jsonl

import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "300" }, seed: { type: "string", default: "1" } },
});
const form = path.join(path.resolve(positionals[0]), "packages/app/src/utils/project-config-form.ts");
const { applyDraftToConfig, configToDraft, METADATA_PROMPT_KEYS } = await import(pathToFileURL(form).href);

const random = randomFrom(Number(values.seed));
const chance = (share) => random() < share;
const pick = (list) => list[Math.floor(random() * list.length)];
const some = (most, make) => Array.from({ length: Math.floor(random() * (most + 1)) }, make);
/** An object with some of these, in any order. */
const with_ = (fields) => {
  const names = Object.keys(fields).filter(() => chance(0.6));
  names.sort(() => random() - 0.5);
  return Object.fromEntries(names.map((name) => [name, fields[name]()]));
};
const text = () => pick(["npm ci", "npm ci\nnpm run build", "", "  ", "\n\nmake\n \n", "echo 'ü 日本'", "\ufeff", "\u0085", "a\r\nb"]);
const commands = () => (chance(0.5) ? text() : some(3, () => (chance(0.9) ? text() : pick([1, null]))));
const port = () => pick([3000, 0, 80.5, 1e21, 65536, "3000", " 0080 ", "$PORT", "", " ", "123456789012345"]);
const kind = () => pick(["service", "service", "long-running", "", " x "]);
const name = () => pick(["dev", "build", "2", "10", "01", " test ", "", "ü"]);
const more = () => pick([1, "x", { a: [1] }, null]);
const script = () => with_({ command: commands, type: kind, port, more });
const prompt = () => with_({ instructions: text, more });
const config = () =>
  with_({
    worktree: () => with_({ setup: commands, teardown: commands, more }),
    scripts: () => Object.fromEntries(some(4, () => [name(), script()])),
    metadataGeneration: () => with_({ title: prompt, branchName: prompt, commitMessage: prompt, pullRequest: prompt, more }),
    more,
  });

for (let story = 0; story < Number(values.stories); story++) {
  const base = chance(0.05) ? null : config();
  let draft = configToDraft(base);
  const shown = () => ({
    setup: draft.setupText,
    teardown: draft.teardownText,
    scripts: draft.scripts.map(({ name, commandText, type, portText }) => [name, commandText, type, portText]),
    prompts: METADATA_PROMPT_KEYS.map((key) => draft.metadataPrompts[key]),
  });
  const read = shown();
  const changes = some(5, () => {
    const at = Math.floor(random() * draft.scripts.length);
    const has = draft.scripts.length > 0;
    const change = pick(["setup", "teardown", "prompt", "add", ...(has ? ["name", "command", "service", "remove"] : [])]);
    const edit = (fields) => (draft = { ...draft, scripts: draft.scripts.map((one, i) => (i === at ? { ...one, ...fields } : one)) });
    if (change === "setup" || change === "teardown") {
      const to = text();
      draft = { ...draft, [`${change}Text`]: to };
      return [change, to];
    }
    if (change === "prompt") {
      const [key, to] = [pick(METADATA_PROMPT_KEYS), text()];
      draft = { ...draft, metadataPrompts: { ...draft.metadataPrompts, [key]: to } };
      return [change, key, to];
    }
    if (change === "add") {
      const added = { id: `new-${random()}`, name: "", commandText: "", commandOriginalKind: "missing", type: "", portText: "", rawEntry: {} };
      draft = { ...draft, scripts: [...draft.scripts, added] };
      return [change];
    }
    if (change === "remove") {
      draft = { ...draft, scripts: draft.scripts.filter((_, i) => i !== at) };
      return [change, at];
    }
    if (change === "service") {
      const is = chance(0.5);
      edit({ type: is ? "service" : "" });
      return [change, at, is];
    }
    const to = change === "name" ? name() : text();
    edit({ [change === "name" ? "name" : "commandText"]: to });
    return [change, at, to];
  });
  // As texts, because the order of the keys counts.
  const written = JSON.stringify(applyDraftToConfig({ draft, base }));
  console.log(JSON.stringify({ base: JSON.stringify(base), read, changes, shown: shown(), written }));
}
