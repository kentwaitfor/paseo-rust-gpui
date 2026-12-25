// Picks out workspaces in random ways with the original app, and writes down which are picked after each step. The
// Rust client has to have the same: see paseo-workspaces/tests/selecting.rs.
//
//   node record-selecting.mjs <Paseo's source, at the version of the port> <file> [--stories 60] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals: [source, file], values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } },
});

const app = await buildApp(source, `
  export * from "@/sidebar-selection/internal/selection-state";
`);

const random = randomFrom(Number(values.seed));
const often = (share = 0.5) => random() < share;
const below = (end) => Math.floor(random() * end);
const pick = (all) => all[below(all.length)];

const KEYS = ["a", "b", "c", "d", "e", "f", "g", "h"];

/** Some of the rows can be in a part of the list that is closed. */
const visible = () => KEYS.filter(() => often(0.85));

function story() {
  const first = pick(KEYS);
  let state = app.enterWorkspaceSelection(first);
  let shown = visible();
  const steps = [];
  for (let count = 4 + below(14); count > 0; count--) {
    if (often(0.1)) shown = visible();
    const step = pick([
      () => ["toggle", pick(KEYS)], () => ["toggle", pick(KEYS)],
      () => ["range", pick(KEYS), shown], () => ["range", pick(KEYS), shown], () => ["range", pick(KEYS), shown],
      () => ["keep", KEYS.filter(() => often(0.8))],
    ])();
    const [what, value, order] = step;
    if (what === "toggle") state = app.toggleWorkspaceSelection(state, value);
    else if (what === "range") state = app.selectWorkspaceRange(state, value, order);
    else state = app.reconcileWorkspaceSelection(state, new Set(value));
    steps.push({ step, picked: [...state.selectedKeys] });
  }
  return { first, steps };
}

const stories = Array.from({ length: Number(values.stories) }, story);
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
