// After Paseo 0.22.4, packages/server/src/terminal/agent-hooks: terminal-agent-hook-setting.test.ts,
// provider-registry.test.ts, claude/claude.test.ts, codex/codex.test.ts and opencode/opencode.test.ts. Those call Paseo's
// functions. Here a daemon does the work, and its settings switch it on and off. Every daemon has a home folder of its
// own, so that no test touches the settings of a real agent.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { chmod, lstat, mkdir, mkdtemp, readFile, realpath, rm, stat, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon, type TestDaemonOptions } from "../../support/daemon-program.ts";

const CLI = path.join(import.meta.dirname, "../../../node_modules/@getpaseo/cli/bin/paseo");
const PLUGIN = path.join(
  import.meta.dirname,
  "../../../../crates/paseo-daemon/src/adapters/agent_hooks/paseo-terminal-activity.js",
);
const CLAUDE = ["UserPromptSubmit", "Stop", "StopFailure", "SessionEnd", "Notification", "PostToolUse"];
const CODEX = ["UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Stop"];
const ON = { config: { daemon: { enableTerminalAgentHooks: true } } };
const WARNING = "Failed to install terminal activity hook provider";

let root: string;
let paths: { claude: string; codex: string; opencode: string };
let daemon: TestDaemon | undefined;
let client: DaemonClient;

beforeEach(async () => {
  root = await realpath(await mkdtemp(path.join(tmpdir(), "terminal-agent-hooks-")));
  paths = {
    claude: path.join(root, "claude", "settings.json"),
    codex: path.join(root, "codex", "hooks.json"),
    opencode: path.join(root, "opencode", "plugins", "paseo-terminal-activity.js"),
  };
});

afterEach(async () => {
  await stop();
  await rm(root, { recursive: true, force: true });
});

async function start(options: TestDaemonOptions = {}): Promise<TestDaemon> {
  daemon = await TestDaemon.start({
    ...options,
    env: {
      CLAUDE_CONFIG_DIR: path.dirname(paths.claude),
      CODEX_HOME: path.dirname(paths.codex),
      OPENCODE_CONFIG_DIR: path.join(root, "opencode"),
      ...options.env,
    },
  });
  client = new DaemonClient({ url: daemon.url });
  await client.connect();
  return daemon;
}

async function stop(): Promise<void> {
  if (!daemon) return;
  await client.close();
  await daemon.close();
  daemon = undefined;
}

const turn = (on: boolean) => client.patchDaemonConfig({ enableTerminalAgentHooks: on });
const command = (agent: string, event: string) =>
  `if [ -n "$PASEO_TERMINAL_ID" ]; then "\${PASEO_HOOK_CLI:-paseo}" hooks ${agent} ${event}; fi`;
const windows = (event: string) =>
  `if defined PASEO_TERMINAL_ID (if defined PASEO_HOOK_CLI ("%PASEO_HOOK_CLI%" hooks codex ${event}) else (paseo hooks codex ${event})) else (exit /b 0)`;
const claudeHook = (event: string) => ({
  matcher: "",
  hooks: [{ type: "command", command: command("claude", event), timeout: 10 }],
});
const codexHook = (event: string) => ({
  matcher: "",
  hooks: [{ type: "command", command: command("codex", event), commandWindows: windows(event), timeout: 10 }],
});
const own = (say: string) => ({ matcher: "", hooks: [{ type: "command", command: say, timeout: 5 }] });
const written = (value: unknown) => `${JSON.stringify(value, null, 2)}\n`;
const only = (events: string[], hook: (event: string) => object) =>
  written({ hooks: Object.fromEntries(events.map((event) => [event, [hook(event)]])) });

async function put(file: string, content: string): Promise<void> {
  await mkdir(path.dirname(file), { recursive: true });
  await writeFile(file, content);
}

describe("applyTerminalAgentHookSetting", () => {
  test("leaves agent configs untouched when the setting is disabled", async () => {
    await start();
    expect((await client.getDaemonConfig()).config.enableTerminalAgentHooks).toBe(false);
    for (const file of Object.values(paths)) expect(existsSync(file)).toBe(false);
  });

  test("installs agent hooks when the setting is enabled", async () => {
    await start(ON);
    expect(await readFile(paths.claude, "utf8")).toBe(only(CLAUDE, claudeHook));
    expect(await readFile(paths.codex, "utf8")).toBe(only(CODEX, codexHook));
    expect(await readFile(paths.opencode, "utf8")).toBe(await readFile(PLUGIN, "utf8"));
    for (const file of Object.values(paths)) {
      expect((await stat(file)).mode & 0o777).toBe(0o600);
      expect((await stat(path.dirname(file))).mode & 0o777).toBe(0o700);
    }
  });

  test("installs on enable and removes hooks on disable when toggled live", async () => {
    await start();
    await turn(true);
    expect(await readFile(paths.claude, "utf8")).toBe(only(CLAUDE, claudeHook));
    expect(existsSync(paths.codex)).toBe(true);
    expect(existsSync(paths.opencode)).toBe(true);
    await turn(false);
    expect(await readFile(paths.claude, "utf8")).toBe(written({ hooks: {} }));
    expect(await readFile(paths.codex, "utf8")).toBe(written({ hooks: {} }));
    expect(existsSync(paths.opencode)).toBe(false);
  });

  test("a start without the setting removes nothing", async () => {
    await put(paths.claude, only(CLAUDE, claudeHook));
    await put(paths.opencode, "// other");
    await start();
    expect(await readFile(paths.claude, "utf8")).toBe(only(CLAUDE, claudeHook));
    expect(await readFile(paths.opencode, "utf8")).toBe("// other");
  });
});

test("installs into the usual folders of the user", async () => {
  const none = { CLAUDE_CONFIG_DIR: undefined, CODEX_HOME: "", OPENCODE_CONFIG_DIR: undefined };
  const { userHome } = await start({ ...ON, env: none });
  expect(existsSync(path.join(userHome, ".claude/settings.json"))).toBe(true);
  expect(existsSync(path.join(userHome, ".codex/hooks.json"))).toBe(true);
  expect(existsSync(path.join(userHome, ".config/opencode/plugins/paseo-terminal-activity.js"))).toBe(true);
  await stop();
  await start({ ...ON, env: { ...none, XDG_CONFIG_HOME: path.join(root, "xdg") } });
  expect(existsSync(path.join(root, "xdg/opencode/plugins/paseo-terminal-activity.js"))).toBe(true);
});

test("keeps what the user has, and removes only Paseo's hooks", async () => {
  const older = { type: "command", command: "/old/paseo hooks claude Stop" };
  await put(
    paths.claude,
    `{"theme":"dark","size":1.0,"many":1e3,"hooks":{"Stop":[{"matcher":"","hooks":[{"type":"command","command":"say done","timeout":5},${JSON.stringify(older)}],"more":[]},7],"PreToolUse":[{"matcher":"Bash","hooks":[]}],"Notification":"odd"},"after":{}}`,
  );
  const oldWindows = { type: "command", command: "say hi", command_windows: "paseo hooks codex Stop" };
  await put(paths.codex, written({ hooks: { Stop: [own("say codex done"), { hooks: [oldWindows] }] } }));
  const claude = (hook: (event: string) => object[], more: object = {}) => ({
    theme: "dark",
    size: 1,
    many: 1000,
    hooks: {
      Stop: [{ ...own("say done"), more: [] }, ...hook("Stop")],
      PreToolUse: [{ matcher: "Bash", hooks: [] }],
      ...more,
    },
    after: {},
  });
  await start(ON);
  const rest = ["Notification", "UserPromptSubmit", "StopFailure", "SessionEnd", "PostToolUse"];
  const added = Object.fromEntries(rest.map((event) => [event, [claudeHook(event)]]));
  const installed = written(claude((event) => [claudeHook(event)], added));
  expect(await readFile(paths.claude, "utf8")).toBe(installed);
  expect(JSON.parse(await readFile(paths.codex, "utf8")).hooks.Stop).toEqual([own("say codex done"), codexHook("Stop")]);
  await turn(false);
  expect(await readFile(paths.claude, "utf8")).toBe(written(claude(() => [])));
  expect(await readFile(paths.codex, "utf8")).toBe(written({ hooks: { Stop: [own("say codex done")] } }));
  await turn(true);
  await turn(false);
  await turn(true);
  const again = Object.fromEntries(CLAUDE.filter((event) => event !== "Stop").map((event) => [event, [claudeHook(event)]]));
  expect(await readFile(paths.claude, "utf8")).toBe(written(claude((event) => [claudeHook(event)], again)));
});

test("does not write a file that is as it should be", async () => {
  await put(paths.claude, only(CLAUDE, claudeHook).trimEnd());
  await put(paths.codex, only(CODEX, codexHook));
  await put(paths.opencode, (await readFile(PLUGIN, "utf8")).trimEnd());
  for (const file of Object.values(paths)) await chmod(file, 0o640);
  await start(ON);
  for (const file of Object.values(paths)) expect((await stat(file)).mode & 0o777).toBe(0o640);
});

test("follows a link to the settings", async () => {
  const real = path.join(root, "dotfiles", "claude.json");
  await put(real, "[]");
  await mkdir(path.dirname(paths.claude));
  await symlink(real, paths.claude);
  await start(ON);
  expect((await lstat(paths.claude)).isSymbolicLink()).toBe(true);
  expect(await readFile(real, "utf8")).toBe(only(CLAUDE, claudeHook));
});

describe("terminal agent hook provider registry", () => {
  test("continues installing provider hooks after one provider fails", async () => {
    await writeFile(path.join(root, "claude"), "");
    await start(ON);
    expect(existsSync(paths.codex)).toBe(true);
    expect(existsSync(paths.opencode)).toBe(true);
    expect(daemon!.log().split(WARNING)).toHaveLength(2);
  });

  test("leaves settings alone that it cannot read", async () => {
    await put(paths.claude, '{ "theme": "dark", // mine\n}');
    await start(ON);
    expect(await readFile(paths.claude, "utf8")).toBe('{ "theme": "dark", // mine\n}');
    expect(existsSync(paths.codex)).toBe(true);
    expect((await turn(false)).config.enableTerminalAgentHooks).toBe(false);
    // The first failure ends the removal, so the others stay.
    expect(existsSync(paths.opencode)).toBe(true);
    expect(daemon!.log()).toContain("Failed to remove terminal activity hooks");
  });
});

test("an installed hook tells what the agent does, only in a terminal of Paseo", { timeout: 60_000 }, async () => {
  await start({ ...ON, env: { PASEO_CLI: CLI } });
  const hooks = JSON.parse(await readFile(paths.claude, "utf8")).hooks;
  const run = (event: string): string => hooks[event][0].hooks[0].command;
  for (const event of CLAUDE) {
    const outside = spawnSync("/bin/sh", ["-c", run(event)], { env: { PATH: "/usr/bin:/bin", PASEO_HOOK_CLI: "paseo" } });
    expect(outside.status).toBe(0);
  }
  const cwd = daemon!.workDir;
  const workspaceId = (await client.openProject(cwd)).workspace!.id;
  const script = path.join(root, "agent.sh");
  // The program that runs the hooks waits for a file before each one.
  const waits = (name: string) => `while [ ! -e "${root}/${name}" ]; do sleep 0.05; done`;
  const asks = `printf '{"notification_type":"permission_prompt"}' | (${run("Notification")})`;
  const steps = [waits("begin"), run("UserPromptSubmit"), waits("ask"), asks, waits("end"), run("Stop"), "sleep 600"];
  await writeFile(script, `PATH="${path.dirname(process.execPath)}:$PATH"\n${steps.join("\n")}\n`);
  const { terminal } = await client.createTerminal(cwd, "agent", undefined, {
    workspaceId,
    command: "/bin/sh",
    args: [script],
  });
  const activity = async () => {
    const { terminals } = await client.listTerminals(undefined, undefined, { workspaceId });
    const now = terminals.find(({ id }) => id === terminal!.id)?.activity;
    return now && [now.state, now.attentionReason ?? null];
  };
  const becomes = (state: string, reason: string | null) =>
    vi.waitFor(async () => expect(await activity()).toEqual([state, reason]), { timeout: 15_000, interval: 50 });
  // With Paseo, a report in the first moments of a terminal can get lost.
  await writeFile(path.join(root, "begin"), "");
  await becomes("working", null);
  await writeFile(path.join(root, "ask"), "");
  await becomes("idle", "needs_input");
  await writeFile(path.join(root, "end"), "");
  await vi.waitFor(async () => expect((await activity())?.[1]).not.toBe("needs_input"), { timeout: 15_000, interval: 50 });
});
