import { afterEach, beforeEach, expect, test } from "vitest";
import { mkdtemp, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

// An ACP program that offers two models and two levels of thinking.
const PROGRAM = `
const { createInterface } = require("node:readline");
if (process.argv.includes("--version")) { console.log("1.5.25"); process.exit(0); }
const send = (message) => process.stdout.write(JSON.stringify({ jsonrpc: "2.0", ...message }) + "\\n");
let model = "a";
const select = (id, category, currentValue, values) => ({
  id, name: id, category, type: "select", currentValue,
  options: values.map((value) => ({ value, name: value })),
});
const offer = () => ({ configOptions: [
  select("model", "model", model, ["a", "b"]),
  select("mode", "mode", "default", ["default", "plan"]),
  select("level", "thought_level", "low", ["low", "high"]),
] });
createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (id === undefined || !method) return;
  let result = {};
  if (method === "initialize") result = { protocolVersion: 1, agentCapabilities: {} };
  if (method === "session/new") result = { sessionId: "s", ...offer() };
  if (method === "session/set_config_option") {
    if (params.configId === "model") model = params.value;
    result = offer();
  }
  send({ id, result });
});
`;

const ADDED = [
  {
    id: "mine",
    label: "Mine",
    isDefault: true,
    thinkingOptions: [
      { id: "x", label: "X" },
      { id: "y", label: "Y", isDefault: true },
      { id: "z", label: "Z", isDefault: false },
    ],
  },
  { id: "plain", label: "Plain" },
];
const MINE = { mine: true, "mine/x": undefined, "mine/y": true, "mine/z": false };

let ctx: DaemonTestContext;
let folder: string;

beforeEach(async () => {
  folder = await realpath(await mkdtemp(path.join(tmpdir(), "default-models-")));
  const program = path.join(folder, "program.cjs");
  await writeFile(program, PROGRAM);
  const command = [process.execPath, program, "acp"];
  const own = { extends: "acp", label: "Own", command };
  ctx = await createDaemonTestContext({
    claude: true,
    providerOverrides: {
      own,
      added: { ...own, additionalModels: ADDED },
      replaced: { ...own, models: ADDED },
      antigravity: { command },
      "my-claude": { extends: "claude", label: "My Claude", additionalModels: ADDED },
    },
  });
});

afterEach(async () => {
  await ctx?.cleanup();
  await rm(folder, { recursive: true, force: true });
});

/** What each model and each of its levels says about being the default. */
async function marks(provider: string) {
  const { models } = await ctx.client.listProviderModels(provider, { cwd: folder });
  return Object.fromEntries(
    models!.flatMap((model) => [
      [model.id, model.isDefault],
      ...(model.thinkingOptions ?? []).map((level) => [`${model.id}/${level.id}`, level.isDefault]),
    ]),
  );
}

test("each provider says in its own way which models and levels are not the default", async () => {
  const levels = (model: string) => ({ [`${model}/low`]: true, [`${model}/high`]: false });
  expect(await marks("own")).toStrictEqual({ a: true, ...levels("a"), b: false, ...levels("b") });

  const unsaid = { "a/low": undefined, "a/high": undefined, "b/low": undefined, "b/high": undefined };
  expect(await marks("antigravity")).toStrictEqual({ a: true, b: false, ...unsaid });

  const codex = Object.values(await marks("codex"));
  expect(codex).toContain(false);
  expect(codex).not.toContain(undefined);

  const claude = Object.values(await marks("claude"));
  expect(claude).toContain(true);
  expect(claude).not.toContain(false);
}, 60_000);

test("a default model of the user makes the provider's own ones not the default", async () => {
  expect(await marks("added")).toMatchObject({ a: false, b: false, ...MINE, plain: false });
  expect(await marks("replaced")).toStrictEqual({ ...MINE, plain: undefined });

  const claude = Object.entries(await marks("my-claude"));
  const models = claude.filter(([id]) => !id.includes("/"));
  expect(models.length).toBeGreaterThan(2);
  expect(models.filter(([, isDefault]) => isDefault !== false)).toEqual([["mine", true]]);
}, 60_000);
