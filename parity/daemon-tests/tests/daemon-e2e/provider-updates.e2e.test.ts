// The updates of the providers' programs. All of them are scripts here, and none of them says a version that the daemon
// would compare with a release, because that goes online.
import { chmod, mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let folder: string;
let ctx: DaemonTestContext;

/** A program that says `version` and does `update` when it is told to update itself. */
async function program(name: string, version: string, update: string): Promise<string> {
  const file = path.join(folder, name);
  const cases = `--version) ${version} ;;\nupdate|upgrade) ${update} ;;\n*) exit 1 ;;`;
  await writeFile(file, `#!/bin/sh\ncase "$1" in\n${cases}\nesac\n`);
  await chmod(file, 0o755);
  return file;
}

/** Everything that a client hears about the updates of a provider. */
async function follow(provider: string) {
  const heard: { type: string; payload: Record<string, any> }[] = [];
  const subscription = ctx.client.observeProviderUpdates(provider);
  subscription.subscribe({
    snapshot: () => {},
    update: (message) => void heard.push(message as (typeof heard)[number]),
  });
  const { update, error } = await subscription.ready;
  expect(error).toBeNull();
  const ended = async () => {
    await expect.poll(() => heard.at(-1)?.payload.operation?.status).toMatch(/succeeded|failed/);
    return heard.at(-1)!.payload.operation;
  };
  const written = () => heard.flatMap(({ payload }) => payload.output ?? []);
  return { update, heard, ended, written, release: () => subscription.release() };
}

function text(output: { type: string; text: string }[], type: string): string {
  return output.filter((piece) => piece.type === type).map((piece) => piece.text).join("");
}

beforeAll(async () => {
  folder = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-programs-")));
  const go = path.join(folder, "go");
  const claude = await program(
    "claude",
    `echo "a wrapper"`,
    `echo "one"; echo "two" >&2; while [ ! -e "${go}" ]; do sleep 0.05; done; echo "three"; touch "${folder}/updated"`,
  );
  const opencode = await program("opencode", `cat "${folder}/version"`, `echo "opencode 2.0.0" > "${folder}/version"`);
  await writeFile(path.join(folder, "version"), "opencode 1.0.0\n");
  const home = path.join(folder, ".codex");
  const installed = path.join(home, "packages", "standalone");
  await mkdir(installed, { recursive: true });
  const codex = await program(".codex/packages/standalone/codex", "echo broken >&2; exit 4", `echo "$CODEX_HOME $@"; exit 7`);
  const killed = await program("killed", "exit 4", "kill -KILL $$");
  const endless = await program("endless", "exit 4", `head -c 70000 /dev/zero | tr '\\0' a; sleep 0.3; echo`);
  ctx = await createDaemonTestContext({
    providerOverrides: {
      claude: { command: [claude] },
      codex: { command: [codex], env: { CODEX_HOME: "/another/account" } },
      opencode: { command: [opencode] },
      missing: { extends: "codex", label: "Missing", command: ["/nowhere/codex"] },
      gone: { extends: "claude", label: "Gone", command: ["/nowhere/claude"] },
      killed: { extends: "codex", label: "Killed", command: [killed] },
      endless: { extends: "claude", label: "Endless", command: [endless] },
      other: { extends: "acp", label: "Other", command: ["/nowhere/agent"] },
    },
  });
});

afterAll(async () => {
  await ctx?.cleanup();
  await rm(folder, { recursive: true, force: true });
});

async function check(provider: string, options?: { refresh: boolean }) {
  const { updateCheck, error } = await ctx.client.checkProviderUpdates(provider, options);
  return error ?? updateCheck;
}

test("says why it cannot look for a newer version", async () => {
  expect(await check("missing")).toEqual({ status: "unknown", message: "Not installed" });
  const silent = "The configured command does not report its version";
  expect(await check("claude")).toEqual({ status: "unknown", message: silent });
  const inspected = await ctx.client.inspectProviderInstallation("codex");
  expect(inspected.installation).toMatchObject({ canUpdate: true, inspection: { status: "error" } });
  expect(await check("codex")).toEqual(inspected.installation!.inspection);
  // Only OpenCode itself knows where its releases are.
  expect(await check("opencode")).toBeNull();
  expect(await check("other")).toBeNull();
  expect(await check("nobody")).toBe("Provider nobody is not configured");
});

test("runs the updater of a provider, and tells everybody how it goes", async () => {
  const first = await follow("claude");
  expect(first.update).toBeNull();
  const started = await ctx.client.updateProvider("claude");
  expect(started.error).toBeNull();
  const { id, startedAt } = started.update!.operation;
  expect(started.update!.operation).toEqual({ status: "running", id, startedAt });
  await expect.poll(() => text(first.written(), "stderr")).toBe("two\n");
  // Who asks again gets the same one.
  const again = await ctx.client.updateProvider("claude");
  expect(again.update!.operation.id).toBe(id);
  const second = await follow("claude");
  expect(second.update!.operation).toEqual({ status: "running", id, startedAt });
  const running = `Running ${path.join(folder, "claude")} update\n`;
  expect(second.update!.output[0]).toEqual({ type: "message", text: running });
  expect(text(second.update!.output, "stderr")).toBe("two\n");
  expect(second.update).not.toHaveProperty("truncated");
  await second.release();

  await writeFile(path.join(folder, "go"), "");
  const message =
    "Claude Code is updated. New agents use the new version; running agents keep theirs until restarted.";
  const ended = await first.ended();
  expect(ended).toEqual({ status: "succeeded", id, startedAt, finishedAt: expect.any(String), message });
  expect(text(first.written(), "stdout")).toBe("one\nthree\n");
  expect(first.heard[0]!.payload).toMatchObject({ provider: "claude", operation: { status: "running" }, output: [] });
  expect(first.heard.at(-1)!.payload.output).toEqual([]);
  expect(await readFile(path.join(folder, "updated"), "utf8")).toBe("");
  // Those who left hear nothing more, and those who come later read how it ended.
  expect(second.heard.filter(({ payload }) => payload.operation?.status === "succeeded")).toEqual([]);
  const late = await follow("claude");
  expect(late.update!.operation).toEqual(ended);
  await ctx.client.inspectProviderInstallation("claude", { refresh: true });
  const later = await follow("claude");
  expect(later.update!.operation).toEqual(ended);
});

test("reads the version again after an update", async () => {
  const version = async () => {
    const { installation } = await ctx.client.inspectProviderInstallation("opencode");
    expect(installation).toMatchObject({ canUpdate: true });
    return installation!.inspection;
  };
  expect(await version()).toEqual({ status: "installed", version: "1.0.0" });
  const updates = await follow("opencode");
  await ctx.client.updateProvider("opencode");
  expect((await updates.ended()).message).toBe(
    "OpenCode is updated. Restart the Paseo daemon to use the new version; agents keep the running OpenCode server " +
      "until then.",
  );
  expect(text(updates.written(), "message")).toBe(`Running ${path.join(folder, "opencode")} upgrade\n`);
  expect(await version()).toEqual({ status: "installed", version: "2.0.0" });
});

test("a failed update stays until the user looks again", async () => {
  const updates = await follow("codex");
  await ctx.client.updateProvider("codex");
  const file = path.join(folder, ".codex/packages/standalone/codex");
  const failed = await updates.ended();
  expect(failed).toMatchObject({ status: "failed", message: `${file} update exited with code 7` });
  // The updater of a program in Codex's own folder gets that folder, whatever account the user has.
  expect(text(updates.written(), "stdout")).toBe(`${path.join(folder, ".codex")} update\n`);
  await check("codex");
  expect((await follow("codex")).update!.operation).toEqual(failed);
  await check("codex", { refresh: true });
  const cleared = { provider: "codex", operationId: failed.id };
  await expect.poll(() => updates.heard.at(-1)).toMatchObject({
    type: "provider.installation.update.cleared",
    payload: cleared,
  });
  expect((await follow("codex")).update).toBeNull();
});

test("says how an update failed", async () => {
  const failure = async (provider: string) => {
    const updates = await follow(provider);
    await ctx.client.updateProvider(provider);
    const { status, message } = await updates.ended();
    expect(status).toBe("failed");
    return message;
  };
  expect(await failure("missing")).toBe("Codex is not installed");
  expect(await failure("gone")).toBe("Claude Code is not installed");
  expect(await failure("killed")).toBe(`${path.join(folder, "killed")} update stopped by SIGKILL`);
  const { update, error } = await ctx.client.updateProvider("other");
  expect([update, error]).toEqual([null, "Provider other cannot update itself"]);
  const nobody = await ctx.client.updateProvider("nobody");
  expect([nobody.update, nobody.error]).toEqual([null, "Provider nobody is not configured"]);
  expect((await follow("nobody")).update).toBeNull();
});

test("keeps the end of a long output", async () => {
  const updates = await follow("endless");
  await ctx.client.updateProvider("endless");
  await updates.ended();
  const { update } = await follow("endless");
  expect(update!.truncated).toBe(true);
  const kept = update!.output.reduce((length, piece) => length + piece.text.length, 0);
  expect(kept).toBeLessThanOrEqual(64 * 1024);
  expect(update!.output.at(-1)!.text.endsWith("\n")).toBe(true);
  expect(text(update!.output, "message")).toBe("");
});

test("older clients cannot follow updates", async () => {
  const legacy = new DaemonClient({ url: ctx.daemon.url, capabilities: { owned_subscriptions: false } });
  await legacy.connect();
  try {
    const refused = "Provider update observation requires owned subscriptions";
    await expect(legacy.observeProviderUpdates("claude").ready).rejects.toThrow(refused);
  } finally {
    await legacy.close();
  }
});
