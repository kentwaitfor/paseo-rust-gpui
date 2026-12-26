// The check `saved-data`: a home folder that the original wrote opens in the daemon under test with the same content.
import { cp, mkdtemp, realpath, rm } from "node:fs/promises";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import type { DaemonClient } from "../support/daemon-client.ts";
import { createDaemonTestContext } from "../support/daemon-test-context.ts";

let folder: string;
const home = () => path.join(folder, "home");
const work = (...names: string[]) => path.join(folder, "work", ...names);

beforeEach(async () => {
  folder = await realpath(await mkdtemp(path.join(tmpdir(), "saved-data-")));
});

afterEach(async () => {
  await rm(folder, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

/** Does something with a daemon on the home folder, and stops the daemon again. */
async function use<T>(original: boolean, act: (client: DaemonClient) => Promise<T>, root = home()): Promise<T> {
  const ctx = await createDaemonTestContext({ original, claude: true, paseoHomeRoot: root, workDir: work() });
  try {
    return await act(ctx.client);
  } finally {
    await ctx.cleanup();
  }
}

function makeRepository(name: string): string {
  const repository = work(name);
  mkdirSync(repository, { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=T", "-c", "user.email=t@example.com", ...args], { cwd: repository });
  git("init", "-q", "-b", "main");
  writeFileSync(path.join(repository, "a.txt"), "a\n");
  git("add", ".");
  git("commit", "-q", "-m", "First");
  return repository;
}

async function workspace(client: DaemonClient, source: Parameters<DaemonClient["createWorkspace"]>[0]["source"]) {
  const created = await client.createWorkspace({ source });
  if (!created.workspace) throw new Error(created.error ?? "There is no workspace");
  return created.workspace;
}

const WAITS = "Do this later";

/** A home as a user leaves it after some days, with something of each kind. */
async function fill(client: DaemonClient): Promise<void> {
  const cwd = makeRepository("first");
  const plain = await workspace(client, { kind: "directory", path: cwd });
  const tree = await workspace(client, { kind: "worktree", cwd, worktreeSlug: "a-tree", baseBranch: "main" });
  const old = await workspace(client, { kind: "worktree", cwd, worktreeSlug: "an-old-tree", baseBranch: "main" });
  const other = await workspace(client, { kind: "directory", path: makeRepository("second") });

  await client.renameProject(plain.projectId ?? "", "The first one");
  await client.setWorkspaceTitle(tree.id, "A tree with a title");
  await client.setWorkspacePinned(tree.id, true);
  await client.setWorkspaceLabel({ workspaceId: tree.id, label: { name: "Later", color: "blue" }, assigned: true });
  await client.setWorkspaceLabel({ workspaceId: other.id, label: { name: "Now", color: "red" }, assigned: true });

  const agent = async (provider: string, place: typeof plain, title?: string) => {
    const made = await client.createAgent({ provider, cwd: place.workspaceDirectory, workspaceId: place.id, title });
    await client.sendMessage(made.id, `Hello from ${place.name}`);
    expect((await client.waitForFinish(made.id, 20_000)).status).toBe("idle");
    return made.id;
  };
  const claude = await agent("claude", plain, "Given");
  await client.sendMessage(claude, "And once more");
  await client.waitForFinish(claude, 20_000);
  await client.updateAgent(claude, { name: "Renamed", labels: { colour: "green" } });
  const codex = await agent("codex", tree);
  await client.clearAgentAttention(codex);
  await client.archiveAgent(await agent("codex", tree, "Put away"));
  await agent("claude", old, "In the old tree");
  await client.createAgent({ provider: "codex", cwd: other.workspaceDirectory, workspaceId: other.id, title: "Never used" });
  await client.archiveWorkspace(old.id);

  const { file } = await client.uploadFile({
    fileName: "notes.txt",
    mimeType: "text/plain",
    bytes: new TextEncoder().encode("uploaded"),
    modifiedAt: "2026-01-01T00:00:00.000Z",
  });
  if (!file) throw new Error("The upload has no file");
  await client.sendAgentMessage(codex, "Read this", { messageId: "with-a-file", attachments: [file] });
  await client.waitForFinish(codex, 20_000);
  await client.clearAgentAttention(codex);

  // Stop keeps what waits until the next message.
  const stopped = await client.createAgent({
    ...{ provider: "codex", modeId: "full-access", title: "Stopped" },
    ...{ cwd: other.workspaceDirectory, workspaceId: other.id },
  });
  await client.sendMessage(stopped.id, "HOLD_CHILD");
  await expect.poll(async () => (await client.fetchAgent(stopped.id))?.agent.status).toBe("running");
  await client.sendMessage(stopped.id, WAITS, { activeTurnBehavior: "queue" });
  await client.cancelAgent(stopped.id);
  await expect.poll(async () => (await client.listAgentQueue(stopped.id)).held).toBe(true);

  const { error } = await client.scheduleCreate({
    name: "Every year",
    prompt: "Say something",
    cadence: { type: "cron", expression: "0 0 1 1 *" },
    target: { type: "new-agent", config: { provider: "codex", cwd: other.workspaceDirectory } },
  });
  if (error) throw new Error(error);
  await client.patchDaemonConfig({ appendSystemPrompt: "Be brief." });
}

/** All that a client can read of it. */
async function read(client: DaemonClient, root = home()) {
  const { entries } = await client.fetchAgentHistory({ page: { limit: 200 } });
  const { entries: open } = await client.fetchAgents({ page: { limit: 200 } });
  const ids = [...new Set([...entries, ...open].map(({ agent }) => agent.id))].sort();
  const timelines = [];
  const waiting = [];
  for (const id of ids) {
    timelines.push(await client.fetchAgentTimeline(id, { direction: "tail", limit: 200, projection: "canonical" }));
  }
  for (const { agent } of open) waiting.push([agent.id, await client.listAgentQueue(agent.id)]);
  return plain({
    agents: open,
    history: entries,
    timelines,
    waiting,
    uploads: await uploads(client, root),
    projects: (await client.listProjects()).projects,
    workspaces: (await client.fetchWorkspaces({ page: { limit: 200 } })).entries,
    archived: await client.listArchivedWorkspaces({ limit: 50 }),
    labels: await client.listWorkspaceLabels(),
    config: followed((await client.getDaemonConfig()).config),
  });
}

const saved = (name: string, root = home()) => path.join(root, ".paseo", name);
const filesIn = (name: string, root = home()) =>
  readdirSync(saved(name, root), { recursive: true, encoding: "utf8" })
    .map((file) => path.join(saved(name, root), file))
    .filter((file) => statSync(file).isFile())
    .sort();

async function uploads(client: DaemonClient, root = home()) {
  const found = [];
  for (const file of filesIn("uploads", root)) {
    // A copy of a folder keeps times less exactly, so they are not compared.
    const { modifiedAt: _, revision: __, ...content } = await client.readFile(path.dirname(file), file);
    found.push([file, content]);
  }
  return found;
}

/** The port has no schedules yet, so it has to leave them alone. */
const schedules = () => filesIn("schedules").map((file) => [file, readFileSync(file, "utf8")]);

/** The settings that both daemons follow. Later parts of the port follow the others. */
function followed({ tools, mcp, relay, cors, app, providers, ...more }: Config) {
  const { metadataGeneration, resumeOnStartup, resumePrompt, appendSystemPrompt, enableTerminalAgentHooks } = more;
  return {
    ...{ mcp, relay, cors, app, providers, metadataGeneration, resumeOnStartup, resumePrompt, appendSystemPrompt },
    ...{ enableTerminalAgentHooks, tools: { enabled: tools?.enabled, orchestration: tools?.groups?.orchestration } },
  };
}
type Config = Awaited<ReturnType<DaemonClient["getDaemonConfig"]>>["config"];

/** Goes on with the conversations, and takes the worktree out of the archive. */
async function goOn(client: DaemonClient): Promise<void> {
  const { entries } = await client.fetchAgents({ page: { limit: 200 } });
  const talked = entries.filter(({ agent }) => agent.title !== "Never used");
  expect(talked.map(({ agent }) => agent.provider).sort()).toEqual(["claude", "codex", "codex"]);
  for (const { agent } of entries) {
    await client.sendMessage(agent.id, "Go on");
    expect((await client.waitForFinish(agent.id, 20_000)).status).toBe("idle");
    await expect.poll(async () => (await client.listAgentQueue(agent.id)).items).toEqual([]);
    expect((await client.waitForFinish(agent.id, 20_000)).status).toBe("idle");
    const { entries: said } = await client.fetchAgentTimeline(agent.id, { direction: "tail", limit: 200 });
    expect(said.filter(({ item }) => item.type === "assistant_message").length).toBeGreaterThan(
      agent.title === "Never used" ? 0 : 1,
    );
    const waited = said.some(({ item }) => item.type === "user_message" && item.text === WAITS);
    expect(waited).toBe(agent.title === "Stopped");
  }
  const [old] = (await client.listArchivedWorkspaces({ limit: 50 })).workspaces;
  if (!old) throw new Error("There is no archived workspace");
  await client.undoWorkspaceArchive(old.workspaceId);
  const { entries: back } = await client.fetchWorkspaces({ page: { limit: 200 } });
  expect(back.map(({ id }) => id)).toContain(old.workspaceId);
}

/** What is new for each request, or for each start of a daemon. */
const NEW = new Set(["requestId", "generation"]);

function plain<T>(value: T): T {
  return JSON.parse(JSON.stringify(value, (key, inner) => (NEW.has(key) ? undefined : inner))) as T;
}

/** Each value that is not the same, by its place. The whole content is too long to read in a failed test. */
function differences(expected: unknown, seen: unknown, at = ""): string[] {
  if (expected && seen && typeof expected === "object" && typeof seen === "object") {
    const [one, other] = [expected, seen] as [Record<string, unknown>, Record<string, unknown>];
    const names = [...new Set([...Object.keys(one), ...Object.keys(other)])];
    return names.flatMap((name) => differences(one[name], other[name], `${at}/${name}`));
  }
  return expected === seen ? [] : [`${at}: ${JSON.stringify(expected)} is now ${JSON.stringify(seen)}`];
}

test("a home folder of the original has the same content", async () => {
  await use(true, fill);
  const copy = path.join(folder, "copy");
  const planned = schedules();
  expect(planned).toHaveLength(1);
  await cp(home(), copy, { recursive: true, verbatimSymlinks: true, preserveTimestamps: true });
  const expected = await use(true, (client) => read(client));
  await rm(home(), { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  await cp(copy, home(), { recursive: true, verbatimSymlinks: true, preserveTimestamps: true });

  expect(differences(expected, await use(false, (client) => read(client)))).toEqual([]);
  await use(false, goOn);
  expect(schedules()).toEqual(planned);
}, 180_000);

/** Goes on with the copied conversations, and archives a copied worktree. Its folder goes, as the command warns. */
async function goOnInPort(client: DaemonClient): Promise<void> {
  const { entries } = await client.fetchAgents({ page: { limit: 200 } });
  expect(entries).toHaveLength(4);
  for (const { agent } of entries) {
    await client.sendMessage(agent.id, "Go on");
    expect((await client.waitForFinish(agent.id, 20_000)).status).toBe("idle");
  }
  const { entries: workspaces } = await client.fetchWorkspaces({ page: { limit: 200 } });
  const tree = workspaces.find(({ title }) => title === "A tree with a title");
  if (!tree) throw new Error("There is no worktree");
  expect(tree.workspaceDirectory.startsWith(home())).toBe(true);
  expect(existsSync(tree.workspaceDirectory)).toBe(true);
  await client.archiveWorkspace(tree.id);
  await expect.poll(() => existsSync(tree.workspaceDirectory)).toBe(false);
}

/** Runs the port's command that copies from a home of Paseo. */
function runImport(answer: string) {
  const env = { PATH: process.env.PATH, HOME: path.join(folder, "nobody"), PASEO_HOME: path.join(folder, "port", ".paseo") };
  const options = { env, input: answer, encoding: "utf8" } as const;
  return spawnSync(process.env.PARITY_DAEMON ?? "", ["import", "--from", path.join(home(), ".paseo")], options);
}

/** Every file with its content, and every folder. */
function everything(top: string): string[] {
  const names = readdirSync(top, { recursive: true, encoding: "utf8" }).sort();
  return names.map((name) => {
    const about = lstatSync(path.join(top, name));
    return `${name} ${about.mtimeMs} ${about.isFile() ? readFileSync(path.join(top, name), "base64") : ""}`;
  });
}

// The original has no such command.
test.skipIf(!process.env.PARITY_DAEMON)("the port copies projects and chats from a home folder of the original", async () => {
  const port = path.join(folder, "port");
  await use(true, async (client) => {
    await fill(client);
    const refused = runImport("yes\n");
    expect(refused.stderr).toContain("Paseo is running");
    expect(refused.stdout).toBe("");
  });
  const before = everything(home());
  for (const answer of ["", "no\n"]) {
    const declined = runImport(answer);
    expect(declined.stdout).toContain("that app can delete the folder");
    expect(declined.stdout).toContain("Nothing was copied.");
    expect(existsSync(port)).toBe(false);
  }

  const done = runImport("yes\n");
  expect(done.stderr).toBe("");
  expect(done.stdout).toContain("New chats: 6");
  expect(everything(home())).toEqual(before);
  expect(readdirSync(path.join(port, ".paseo")).sort()).toEqual(["agents", "paseo.db", "projects", "uploads"]);

  const inPort = await use(false, (client) => read(client, port), port);
  const expected = await use(true, (client) => read(client));
  // The port has its own settings, and the messages that wait stay with Paseo.
  // A project without a remote has a key with the id of its daemon.
  const copied = ({ waiting: _, config: __, ...content }: Awaited<ReturnType<typeof read>>) =>
    JSON.parse(JSON.stringify(content).replace(/host:srv_[0-9a-f]+/g, "host:own")) as object;
  const from = JSON.stringify(path.join(home(), ".paseo", "uploads")).slice(1, -1);
  const to = JSON.stringify(path.join(port, ".paseo", "uploads")).slice(1, -1);
  const moved = JSON.parse(JSON.stringify(copied(expected)).replaceAll(from, to)) as object;
  expect(differences(moved, copied(inPort))).toEqual([]);
  expect(inPort.waiting.flatMap(([, queue]) => (queue as { items: unknown[] }).items)).toEqual([]);

  // The providers keep their own files in the user's home, which both daemons share outside of a test.
  for (const name of [".claude", ".codex"]) await cp(path.join(home(), name), path.join(port, name), { recursive: true, force: true });
  await use(false, goOnInPort, port);
  const again = runImport("yes\n");
  expect(again.stdout).toContain("New projects: 0");
  expect(again.stdout).toContain("New chats: 0");
}, 180_000);
