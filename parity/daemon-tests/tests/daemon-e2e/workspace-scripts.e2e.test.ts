// Not from Paseo: 0.22.4 checks this inside of its own modules only, among others in workspace-scripts-service.test.ts,
// worktree-bootstrap.test.ts, workspace-service-port-allocator.test.ts and project-config-session.test.ts.
import { execFileSync } from "node:child_process";
import { chmod, mkdir, readFile, readdir, realpath, stat, symlink, writeFile } from "node:fs/promises";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext({ config: { worktrees: { servicePorts: { range: "42100-42199" } } } });
});

afterEach(async () => {
  await ctx.cleanup();
}, 60_000);

const LONG = { timeout: 20_000, interval: 50 };

const SERVER = `node -e "require('fs').writeFileSync('env-' + process.argv[1], JSON.stringify(process.env)); require('http').createServer((q, a) => a.end()).listen(process.env.PASEO_PORT, process.env.HOST)"`;

/** A folder with this `paseo.json`, and its workspace. */
async function open(config: unknown, name = "project") {
  const folder = path.join(ctx.daemon.workDir, name);
  await mkdir(folder, { recursive: true });
  await writeFile(path.join(folder, "paseo.json"), typeof config === "string" ? config : JSON.stringify(config));
  const opened = await ctx.client.openProject(folder);
  expect(opened.error).toBeNull();
  return { folder, id: opened.workspace!.id, shown: opened.workspace!.scripts };
}

const git = (folder: string, ...args: string[]) =>
  execFileSync("git", ["-c", "user.name=T", "-c", "user.email=t@example.com", ...args], { cwd: folder });

const script = (scriptName: string, more: object) => ({
  scriptName,
  type: "script",
  hostname: scriptName,
  port: null,
  localProxyUrl: null,
  publicProxyUrl: null,
  proxyUrl: null,
  tunnel: null,
  lifecycle: "stopped",
  health: null,
  exitCode: null,
  terminalId: null,
  ...more,
});

async function environmentOf(folder: string, name: string): Promise<Record<string, string>> {
  const file = path.join(folder, `env-${name}`);
  await expect.poll(async () => (await readFile(file, "utf8").catch(() => "")).endsWith("}"), LONG).toBe(true);
  return JSON.parse(await readFile(file, "utf8"));
}

const list = async (workspace: string) => {
  const { scripts, error } = await ctx.client.listWorkspaceScripts(workspace);
  expect(error).toBeNull();
  return scripts!;
};

describe("services", () => {
  test("a service gets a port, knows the others, and shows whether it listens", async () => {
    const { folder, id, shown } = await open({
      scripts: {
        "web-10": { type: "service", command: `${SERVER} web`, port: 42_011 },
        "web-9": { type: "service", command: `${SERVER} api` },
        dead: { type: "service", command: "sleep 600" },
        check: { command: "echo ok" },
        empty: { command: "  " },
      },
    });
    expect(shown).toEqual([
      script("check", {}),
      script("dead", { type: "service" }),
      script("web-9", { type: "service" }),
      script("web-10", { type: "service", port: 42_011 }),
    ]);

    const started = await ctx.client.startWorkspaceScriptWithStatus(id, "web-9");
    expect(started.error).toBeNull();
    const { port, terminalId } = started.script!;
    expect(port).toBeGreaterThanOrEqual(42_100);
    expect(port).toBeLessThanOrEqual(42_199);
    expect(started.script).toEqual(
      script("web-9", { type: "service", port, terminalId, lifecycle: "running" }),
    );
    const env = await environmentOf(folder, "api");
    expect(env).toMatchObject({
      HOST: "127.0.0.1",
      PASEO_PORT: String(port),
      PASEO_URL: `http://localhost:${port}`,
      PASEO_WORKSPACE_ID: id,
      PASEO_TERMINAL_ID: terminalId,
      PASEO_SERVICE_WEB_9_PORT: String(port),
      PASEO_SERVICE_WEB_9_URL: `http://localhost:${port}`,
      PASEO_SERVICE_WEB_10_PORT: "42011",
      PASEO_SERVICE_WEB_10_URL: "http://localhost:42011",
      PASEO_SERVICE_DEAD_URL: `http://localhost:${env.PASEO_SERVICE_DEAD_PORT}`,
    });

    const terminals = await ctx.client.listTerminals(folder);
    expect(terminals.terminals).toEqual([
      expect.objectContaining({ id: terminalId, name: "web-9", isScript: true, workspaceId: id, cwd: folder }),
    ]);
    const dead = await ctx.client.startWorkspaceScriptWithStatus(id, "dead");
    expect(String(dead.script!.port)).toBe(env.PASEO_SERVICE_DEAD_PORT);
    const health = async () => (await list(id)).map(({ health }) => health);
    expect(await health()).toEqual([null, null, null, null]);
    await expect.poll(health, LONG).toEqual([null, "unhealthy", "healthy", null]);

    const again = await ctx.client.startWorkspaceScriptWithStatus(id, "web-9");
    expect(again).toMatchObject({ script: null, error: "Script 'web-9' is already running" });
    const stopped = await ctx.client.stopWorkspaceScript(id, "web-9");
    expect(stopped.error).toBeNull();
    const { exitCode } = stopped.script!;
    expect(stopped.script).toEqual(script("web-9", { type: "service", terminalId, exitCode }));
    expect((await ctx.client.listTerminals(folder)).terminals.map(({ name }) => name)).toEqual(["dead"]);

    // It gets another port the next time, which the others hear when they start.
    const next = await ctx.client.startWorkspaceScriptWithStatus(id, "web-9");
    expect(next.script!.terminalId).not.toBe(terminalId);
    const fixed = await ctx.client.startWorkspaceScriptWithStatus(id, "web-10");
    expect(fixed.script!.port).toBe(42_011);
    expect(await environmentOf(folder, "web")).toMatchObject({
      PASEO_PORT: "42011",
      PASEO_SERVICE_WEB_9_PORT: String(next.script!.port),
    });
  }, 60_000);

  test("a program of the project can choose the port", async () => {
    const { folder, id } = await open({
      worktree: { servicePorts: { portScript: "./port.sh" } },
      scripts: { web: { type: "service", command: `${SERVER} web` } },
    });
    const start = async (program: string) => {
      await writeFile(path.join(folder, "port.sh"), `#!/bin/sh\n${program}\n`);
      await chmod(path.join(folder, "port.sh"), 0o755);
      return ctx.client.startWorkspaceScriptWithStatus(id, "web");
    };
    for (const [program, error] of [
      ["echo 1 2", "must print exactly one TCP port"],
      ["echo 65536", "returned invalid TCP port '65536'"],
      ["echo why >&2; exit 3", `failed: Command failed: ./port.sh web ${id}  ${folder}\nwhy\n`],
      ["yes", "failed: stdout maxBuffer length exceeded"],
    ]) {
      expect(await start(program!)).toMatchObject({
        script: null,
        error: `Service port script './port.sh' ${error}`,
      });
    }
    expect((await start("echo $PASEO_SCRIPTNAME >&2; echo 42012")).script).toMatchObject({ port: 42_012 });
  });

  test("services with the same name in variables do not start", async () => {
    const service = { type: "service", command: "sleep 600" };
    const { id } = await open({ scripts: { "a-b": service, a_b: service, twin: { ...service, port: 42_013 } } });
    expect((await ctx.client.startWorkspaceScriptWithStatus(id, "a-b")).error).toBe(
      "Service env name collision for A_B: a-b, a_b",
    );
    const other = await open(
      { scripts: { one: { ...service, port: 42_013 }, two: { ...service, port: 42_013 } } },
      "other",
    );
    expect((await ctx.client.startWorkspaceScriptWithStatus(other.id, "one")).error).toBe(
      "Service 'two' has a duplicate port 42013",
    );
    expect(await ctx.client.listTerminals()).toMatchObject({ terminals: [] });
  });
});

describe("scripts", () => {
  test("a script runs again in its terminal", async () => {
    // Only zsh tells how a command ended, and the daemon may have another shell here. So the command says it itself.
    const { folder, id } = await open({
      scripts: { check: { command: `echo "$PASEO_TERMINAL_ID" >> ran; printf '\\033]633;D;%d\\007' $(wc -l < ran)` } },
    });
    const first = await ctx.client.startWorkspaceScript(id, "check");
    expect(first).toMatchObject({ workspaceId: id, scriptName: "check", error: null });
    const { terminalId } = first;
    await expect.poll(() => list(id), LONG).toEqual([script("check", { terminalId, exitCode: 1 })]);
    const second = await ctx.client.startWorkspaceScriptWithStatus(id, "check");
    expect(second.script).toMatchObject({ terminalId });
    await expect.poll(() => list(id), LONG).toEqual([script("check", { terminalId, exitCode: 2 })]);
    expect(await readFile(path.join(folder, "ran"), "utf8")).toBe(`${terminalId}\n${terminalId}\n`);
    expect((await ctx.client.stopWorkspaceScript(id, "check")).error).toBe("Script 'check' is not running");
    // The terminal stays the script's, and a new one takes its place when it is gone.
    expect((await ctx.client.listTerminals(folder)).terminals).toMatchObject([{ id: terminalId, isScript: true }]);
    await ctx.client.killTerminal(terminalId!);
    const third = await ctx.client.startWorkspaceScriptWithStatus(id, "check");
    expect(third.error).toBeNull();
    expect(third.script!.terminalId).not.toBe(terminalId);
  }, 60_000);

  test("says why a script does not start", async () => {
    const { folder, id } = await open({ scripts: { check: { command: "sleep 600" }, "not a script": 7 } });
    const start = (workspace: string, name: string) => ctx.client.startWorkspaceScriptWithStatus(workspace, name);
    const refused = (scriptName: string, error: string) => ({ scriptName, script: null, error });
    for (const name of ["other", "not a script"]) {
      expect(await start(id, name)).toMatchObject(refused(name, `Script '${name}' is not configured in paseo.json`));
    }
    expect(await start("missing", "check")).toMatchObject(refused("check", "Workspace not found: missing"));
    expect(await ctx.client.startWorkspaceScript("missing", "check")).toMatchObject({
      terminalId: null,
      error: "Workspace not found: missing",
    });
    expect(await ctx.client.listWorkspaceScripts("missing")).toMatchObject({
      scripts: [],
      error: "Workspace not found: missing",
    });

    // One that runs still shows without its file.
    const { script: running } = await start(id, "check");
    await writeFile(path.join(folder, "paseo.json"), "{");
    expect(await list(id)).toEqual([running]);
    const { error } = await start(id, "check");
    expect(error).toMatch(`Failed to parse paseo.json at ${folder}/paseo.json: `);
    await writeFile(path.join(folder, "paseo.json"), " ".repeat(256 * 1024 + 1));
    expect((await start(id, "check")).error).toBe(
      `Failed to parse paseo.json at ${folder}/paseo.json: paseo.json must be a regular file of at most 262144 bytes`,
    );
    const archived = await ctx.client.archiveWorkspace(id);
    expect(archived.error).toBeNull();
    expect(await ctx.client.listTerminals()).toMatchObject({ terminals: [] });
    expect(await list(id)).toEqual([]);
  }, 60_000);
});

describe("paseo.json", () => {
  test("is read and saved for a project, but not over somebody else's changes", async () => {
    const { folder } = await open("\ufeff{ \"other\": 1, \"scripts\": { \"b\": { \"extra\": [], \"command\": \"c\" } } }");
    const config = { scripts: { b: { command: "c", extra: [] } }, other: 1 };
    const read = await ctx.client.readProjectConfig(`${folder}/`);
    const { mtimeMs, size } = await stat(path.join(folder, "paseo.json"));
    const revision = { mtimeMs, size };
    expect(read).toEqual({ requestId: read.requestId, repoRoot: folder, ok: true, config, revision });
    await symlink(folder, path.join(ctx.daemon.workDir, "link"));
    const link = await ctx.client.readProjectConfig(path.join(ctx.daemon.workDir, "link"));
    expect(link).toMatchObject({ repoRoot: folder, ok: true, revision });

    const save = (expectedRevision: typeof revision | null, changed: object = {}) =>
      ctx.client.writeProjectConfig({ repoRoot: folder, config: { ...config, ...changed }, expectedRevision });
    const stale = { code: "stale_project_config", currentRevision: revision };
    expect(await save(null)).toMatchObject({ repoRoot: folder, ok: false, error: stale });
    expect(await save({ mtimeMs, size: size + 1 })).toMatchObject({ ok: false, error: stale });
    const saved = await save(revision, { worktree: { teardownTimeoutMs: 1, setup: ["x"] } });
    const now = await stat(path.join(folder, "paseo.json"));
    const text = await readFile(path.join(folder, "paseo.json"), "utf8");
    expect(saved).toEqual({
      requestId: saved.requestId,
      repoRoot: folder,
      ok: true,
      config: JSON.parse(text),
      revision: { mtimeMs: now.mtimeMs, size: now.size },
    });
    expect(text).toBe(
      `${JSON.stringify({ worktree: { setup: ["x"], teardownTimeoutMs: 1 }, ...config }, null, 2)}\n`,
    );
    expect(await readdir(folder)).toEqual(["paseo.json"]);

    await writeFile(path.join(folder, "paseo.json"), JSON.stringify({ worktree: { setup: 7 } }));
    const wrong = await ctx.client.readProjectConfig(folder);
    expect(wrong).toMatchObject({ repoRoot: folder, ok: false, error: { code: "invalid_project_config" } });
    const nowhere = await ctx.client.readProjectConfig("/nowhere");
    expect(nowhere).toMatchObject({ repoRoot: "/nowhere", ok: false, error: { code: "project_not_found" } });
  });

  test("shows whether the setup of worktrees was committed", async () => {
    const folder = path.join(ctx.daemon.workDir, "repository");
    await mkdir(folder);
    git(folder, "init", "--quiet", "--initial-branch", "main");
    expect((await ctx.client.openProject(folder)).error).toBeNull();
    const isNew = async () => {
      const read = await ctx.client.readProjectConfig(folder);
      if (!read.ok) throw new Error(read.error.code);
      return "hasUncommittedWorktreeSetupChanges" in read ? read.hasUncommittedWorktreeSetupChanges : "unknown";
    };
    expect(await isNew()).toBe("unknown");
    git(folder, "commit", "--quiet", "--allow-empty", "--message", "empty");
    expect(await isNew()).toBe(false);
    const first = await ctx.client.writeProjectConfig({
      repoRoot: await realpath(folder),
      config: { worktree: { setup: "npm ci" } },
      expectedRevision: null,
    });
    expect(first).toMatchObject({ ok: true, hasUncommittedWorktreeSetupChanges: true });
    git(folder, "add", ".");
    git(folder, "commit", "--quiet", "--message", "setup");
    expect(await isNew()).toBe(false);
    await writeFile(
      path.join(folder, "paseo.json"),
      JSON.stringify({ worktree: { setup: ["npm ci", " "] }, scripts: {} }),
    );
    expect(await isNew()).toBe(false);
    await writeFile(path.join(folder, "paseo.json"), JSON.stringify({ worktree: { setup: ["npm test"] } }));
    expect(await isNew()).toBe(true);
  });
});
