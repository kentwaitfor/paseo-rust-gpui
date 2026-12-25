import { afterEach, beforeEach, expect, test } from "vitest";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;
let root: string;

beforeEach(async () => {
  root = realpathSync(mkdtempSync(path.join(tmpdir(), "workspace-labels-")));
  await start();
});

afterEach(async () => {
  await ctx?.cleanup();
  rmSync(root, { recursive: true, force: true });
});

/** Starts the daemon, again with what it saved if it ran before. */
async function start() {
  ctx = await createDaemonTestContext({ paseoHomeRoot: path.join(root, "home") });
}

async function open(name: string): Promise<string> {
  const folder = path.join(root, name);
  mkdirSync(folder);
  return (await ctx.client.openProject(folder)).workspace!.id;
}

type Color = "red" | "blue" | "sky";

function label(workspaceId: string, name: string, color: Color = "blue", assigned = true) {
  return ctx.client.setWorkspaceLabel({ workspaceId, label: { name, color }, assigned });
}

async function shown() {
  const { entries } = await ctx.client.fetchWorkspaces();
  return Object.fromEntries(entries.map((entry) => [entry.id, entry.labels]));
}

function saved(name: string): string {
  return path.join(ctx.daemon.paseoHome, "projects", name);
}

test("a label is the same whatever its spaces and capitals, and keeps its first color", async () => {
  const [a, b] = [await open("a"), await open("b")];
  const qa = { name: "Needs QA", color: "blue" };
  expect(await label(a, "  Needs \n QA ")).toMatchObject({ label: qa, workspaceLabels: ["Needs QA"] });
  expect(await label(b, "needs qa", "red")).toMatchObject({ label: qa, workspaceLabels: ["Needs QA"] });
  expect(await shown()).toEqual({ [a]: ["Needs QA"], [b]: ["Needs QA"] });

  expect(await label(b, "NEEDS QA", "red", false)).toMatchObject({ label: qa, workspaceLabels: [] });
  // Taking off a label that nobody has does not make it.
  await label(b, "other", "red", false);
  expect((await ctx.client.listWorkspaceLabels()).labels).toEqual([qa]);
  expect(await shown()).toEqual({ [a]: ["Needs QA"], [b]: undefined });
});

test("labels change and go everywhere at once", async () => {
  const [a, b] = [await open("a"), await open("b")];
  await label(a, "one");
  await label(a, "two");
  await label(b, "one");
  await ctx.client.archiveWorkspace(b);

  const recolored = await ctx.client.updateWorkspaceLabel({ name: "ONE", color: "sky" });
  expect(recolored).toMatchObject({ label: { name: "one", color: "sky" }, affectedWorkspaceCount: 0 });
  // Archived workspaces count too.
  const renamed = await ctx.client.updateWorkspaceLabel({ name: "one", newName: "first" });
  expect(renamed).toMatchObject({ label: { name: "first", color: "sky" }, affectedWorkspaceCount: 2 });
  expect(await shown()).toEqual({ [a]: ["first", "two"] });

  expect(await ctx.client.inspectWorkspaceLabelDelete({ name: "first" })).toMatchObject({ affectedWorkspaceCount: 2 });
  expect(await ctx.client.deleteWorkspaceLabel({ name: "First" })).toMatchObject({ affectedWorkspaceCount: 2 });
  expect(await ctx.client.deleteWorkspaceLabel({ name: "first" })).toMatchObject({ affectedWorkspaceCount: 0 });
  expect(await shown()).toEqual({ [a]: ["two"] });
});

test("what cannot be done is refused with a code", async () => {
  const [a, gone] = [await open("a"), await open("gone")];
  await label(a, "one");
  await label(a, "two");
  await ctx.client.archiveWorkspace(gone);
  const refused = async (request: Promise<unknown>, code: string) => expect(await request.catch((error) => error)).toMatchObject({ code });
  await refused(label(a, " \t"), "label_name_empty");
  await refused(label("wks_unknown", "x"), "workspace_not_found");
  await refused(label(gone, "x"), "workspace_not_found");
  await refused(ctx.client.updateWorkspaceLabel({ name: "x", color: "red" }), "label_not_found");
  await refused(ctx.client.updateWorkspaceLabel({ name: "one", newName: "TWO", color: "red" }), "label_name_taken");
  await refused(ctx.client.updateWorkspaceLabel({ name: "one", newName: "" }), "label_name_empty");
  await refused(ctx.client.deleteWorkspaceLabel({ name: "" }), "label_name_empty");
  const { labels } = await ctx.client.listWorkspaceLabels();
  expect(labels).toEqual([{ name: "one", color: "blue" }, { name: "two", color: "blue" }]);
});

test("a client that keeps a copy hears what changed, and asks only for what it missed", async () => {
  const a = await open("a");
  const news: unknown[] = [];
  ctx.client.on("workspace.label.update", ({ payload }) => news.push(payload));
  const { sync } = await ctx.client.observeWorkspaceLabels().ready;
  expect(sync).toMatchObject({ mode: "snapshot", headSeq: 0 });

  await label(a, "one");
  await ctx.client.updateWorkspaceLabel({ name: "one", newName: "first" });
  await label(a, "short");
  await ctx.client.deleteWorkspaceLabel({ name: "short" });
  await expect.poll(() => news).toMatchObject([
    { kind: "upsert", label: { name: "one" }, seq: 1 },
    { kind: "upsert", label: { name: "first" }, previousName: "one", seq: 2 },
    { kind: "upsert", label: { name: "short" }, seq: 3 },
    { kind: "remove", name: "short", seq: 4 },
  ]);

  const { generation } = sync;
  const missed = await ctx.client.listWorkspaceLabels({ sync: { generation, afterSeq: 1 } });
  // What came and went in the meantime is no news.
  expect(missed.labels).toEqual([{ name: "first", color: "blue" }]);
  expect(missed.sync).toEqual({ mode: "changes", generation, headSeq: 4, removals: [{ name: "one", seq: 2 }] });
  const other = await ctx.client.listWorkspaceLabels({ sync: { generation: "other", afterSeq: 1 } });
  expect(other.sync.mode).toBe("snapshot");
});

test("labels are there after a restart, and a change that was cut short is taken back", async () => {
  const a = await open("a");
  await label(a, "one");
  await ctx.cleanup();
  const workspaces = JSON.parse(readFileSync(saved("workspaces.v2.json"), "utf8"));
  const before = { workspaceId: a, labels: ["one"], updatedAt: workspaces[0].updatedAt };
  const one = [{ name: "one", color: "blue" }];
  const two = [{ name: "two", color: "blue" }];
  writeFileSync(saved("workspaces.v2.json"), JSON.stringify([{ ...workspaces[0], labels: ["two"] }]));
  writeFileSync(saved("workspace-labels.json"), JSON.stringify(two));
  const note = { phase: "prepared", beforeLabels: one, afterLabels: two, beforeWorkspaces: [before], afterWorkspaces: [] };
  writeFileSync(saved("workspace-labels.transaction.json"), JSON.stringify(note));

  await start();
  expect((await ctx.client.listWorkspaceLabels()).labels).toEqual(one);
  expect(await shown()).toEqual({ [a]: ["one"] });
});

test("a workspace is pinned until it is not", async () => {
  const a = await open("a");
  const pinned = async () => (await ctx.client.fetchWorkspaces()).entries[0]?.pinnedAt;
  const { pinnedAt } = await ctx.client.setWorkspacePinned(a, true);
  expect(Date.parse(pinnedAt!)).toBeGreaterThan(0);
  expect(await pinned()).toBe(pinnedAt);
  expect(await ctx.client.setWorkspacePinned(a, false)).toEqual({ pinnedAt: null });
  expect(await pinned()).toBeNull();
  await expect(ctx.client.setWorkspacePinned("wks_unknown", true)).rejects.toThrow("Workspace not found");
});

test("notes on workspaces and agents change one by one", async () => {
  const workspaceId = await open("a");
  expect(await ctx.client.setWorkspaceMetadata(workspaceId, { issue: "#1", deep: { a: [1] } })).toEqual({ issue: "#1", deep: { a: [1] } });
  expect(await ctx.client.setWorkspaceMetadata(workspaceId, { issue: null, deep: 2 })).toEqual({ deep: 2 });
  expect((await ctx.client.fetchWorkspaces()).entries[0]?.metadata).toEqual({ deep: 2 });
  await expect(ctx.client.setWorkspaceMetadata("wks_unknown", {})).rejects.toThrow("Workspace not found");

  const agent = await ctx.client.createAgent({ provider: "codex", cwd: path.join(root, "a"), workspaceId, metadata: { made: true } });
  expect(await ctx.client.setAgentMetadata(agent.id, { made: null, issue: "#2" })).toEqual({ issue: "#2" });
  await ctx.client.archiveAgent(agent.id);
  expect(await ctx.client.setAgentMetadata(agent.id, { more: 1 })).toEqual({ issue: "#2", more: 1 });
  const { entries } = await ctx.client.fetchAgents({ filter: { includeArchived: true } });
  expect(entries[0]?.agent.metadata).toEqual({ issue: "#2", more: 1 });
});
