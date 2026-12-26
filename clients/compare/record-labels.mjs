// Follows random labels of workspaces with the original app, and chooses some for a workspace, and writes down what it
// has and shows after each step. The Rust client has to have the same: see paseo-workspaces/tests/labels.rs.
//
//   node record-labels.mjs <Paseo's source, at the version of the port> <file> [--stories 60] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp } from "./original-app.mjs";
import { randomFrom, settle } from "./played.mjs";

const { positionals: [source, file], values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "60" }, seed: { type: "string", default: "1" } },
});

const app = await buildApp(source, `
  export { HostWorkspaceLabelReplica } from "@/workspace-labels/internal/host-replica";
  export {
    createWorkspaceLabelPickerModel, projectWorkspaceLabels, selectWorkspaceLabelDefinitions,
  } from "@/workspace-labels/index";
  export { normalizeWorkspaceLabelName, WORKSPACE_LABEL_COLORS } from "@getpaseo/protocol/workspace-labels";
`);

const random = randomFrom(Number(values.seed));
const often = (share = 0.5) => random() < share;
const below = (end) => Math.floor(random() * end);
const pick = (all) => all[below(all.length)];
const some = (all, share) => all.filter(() => often(share));

/**
 * Several ways to write some of them, with every kind of space. None has an accent, because ours does not sort those as
 * a browser does: see paseo-workspaces/src/collation.rs.
 */
const NAMES = [
  "Urgent", "urgent", " URGENT ", "Needs review", "needs\u00a0 review", "Needs\ufeffreview", "emile",
  "Zebra", "Zebra\u0085stripes", "Apfel", "bug 10", "bug 9", "Bug-9", "ΟΔΟΣ", "οδος", "日本", "_later", "2nd",
];
/** Daemons keep the names in order. */
const label = () => ({ name: app.normalizeWorkspaceLabelName(pick(NAMES)), color: pick(app.WORKSPACE_LABEL_COLORS) });

/** What a daemon could say next, and now and then what it said before or for another list. */
function said(cursor) {
  const generation = cursor && often(0.9) ? cursor.generation : pick(["one", "two"]);
  const seq = (cursor?.afterSeq ?? 0) + (often(0.8) ? 1 : below(4));
  if (!cursor || often(0.2)) {
    const mode = !cursor || often() ? "snapshot" : "changes";
    const removals = mode === "changes" ? some(NAMES, 0.1).map((name) => ({ name, seq })) : [];
    const sync = { mode, generation, headSeq: seq + below(3), removals };
    return ["list", { requestId: "r", subscriptionId: null, labels: Array.from({ length: below(6) }, label), sync }];
  }
  if (often(0.25)) return ["update", { kind: "remove", generation, seq, name: pick(NAMES) }];
  const before = often(0.3) ? { previousName: pick([...NAMES, ""]) } : {};
  return ["update", { kind: "upsert", generation, seq, label: label(), ...before }];
}

async function story() {
  const replica = new app.HostWorkspaceLabelReplica();
  const asked = [];
  const model = app.createWorkspaceLabelPickerModel({
    mutate: (input) => new Promise((resolve, reject) => asked.push({ input, resolve, reject })),
  });
  let assigned = [];
  let status = "online";
  const steps = [];
  for (let count = 5 + below(20); count > 0; count--) {
    const { rows } = model.snapshot();
    const step = pick([
      () => said(replica.snapshot().cursor), () => said(replica.snapshot().cursor), () => said(replica.snapshot().cursor),
      () => ["assigned", some(NAMES, 0.2)],
      () => ["status", pick(["online", "online", "offline", "unsupported"])],
      () => (rows.length > 0 ? ["toggle", pick(rows).name] : ["none"]), () => (rows.length > 0 ? ["toggle", pick(rows).name] : ["none"]),
      () => (asked.length > 0 ? ["answer", below(asked.length), often() ? null : "disk full"] : ["none"]),
    ])();
    const [what, value, why] = step;
    let result = null;
    if (what === "none") continue;
    if (what === "list") replica.applyList(value);
    else if (what === "update") result = replica.applyUpdate({ type: "workspace.label.update", payload: value });
    else if (what === "assigned") assigned = value;
    else if (what === "status") status = value;
    else if (what === "toggle") {
      const before = asked.length;
      const { name, color, assigned: is } = rows.find((row) => row.name === value);
      void model.toggle({ name, color }, !is);
      result = asked.length > before ? asked.at(-1).input : null;
    } else {
      const [{ input, resolve, reject }] = asked.splice(value, 1);
      if (why) reject(new Error(why));
      else resolve();
      result = input;
    }
    await settle();
    const { labels, cursor } = replica.snapshot();
    const hostsById = { host: { serverId: "host", status, error: null, labels } };
    // As in picker.tsx.
    model.sync({ labels: app.projectWorkspaceLabels(hostsById, "host").labels, assigned, online: status === "online" });
    const { rows: choices, error, pendingNames } = model.snapshot();
    const named = app.selectWorkspaceLabelDefinitions({ hostsById, serverId: "host", names: assigned });
    steps.push({ step, result, shown: { labels, cursor: cursor ?? null, named, choices, error, pending: pendingNames.sort() } });
  }
  return { steps };
}

const stories = [];
for (let count = Number(values.stories); count > 0; count--) stories.push(await story());
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} stories`);
