// The options `--no-mcp` and `--no-inject-mcp` of the daemon, which turn its tools off whatever config.json says.
// This is our own test. It compares the port with Paseo 0.22.4.
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { expect, test } from "vitest";
import { PATH, Tools } from "../../support/agent-tools.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

async function withDaemon(
  args: string[],
  daemonSettings: object,
  use: (client: DaemonClient, daemon: TestDaemon) => Promise<void>,
): Promise<void> {
  const daemon = await TestDaemon.start({ args, config: { daemon: daemonSettings } });
  const client = new DaemonClient({ url: daemon.url });
  try {
    await client.connect();
    await use(client, daemon);
  } finally {
    await client.close();
    await daemon.close();
  }
}

const url = (daemon: TestDaemon) => `http://127.0.0.1:${daemon.port}${PATH}`;

async function switches(client: DaemonClient): Promise<unknown> {
  const { config } = await client.getDaemonConfig();
  return { served: config.mcp?.enabled, forAgents: config.mcp?.injectIntoAgents, tools: config.tools?.enabled };
}

/** Whether a new agent gets the daemon's tools. */
async function agentHasTools(client: DaemonClient, daemon: TestDaemon): Promise<boolean> {
  await client.createAgent({ config: { provider: "codex", cwd: daemon.workDir } });
  const config = daemon.codex.requests("thread/start").at(-1)?.params.config as Record<string, unknown> | undefined;
  return config?.["mcp_servers.paseo"] !== undefined;
}

async function changeFile(client: DaemonClient, daemon: TestDaemon, change: object): Promise<unknown> {
  const file = path.join(daemon.paseoHome, "config.json");
  const settings = JSON.parse(readFileSync(file, "utf8")) as { daemon: object };
  writeFileSync(file, JSON.stringify({ ...settings, daemon: { ...settings.daemon, ...change } }));
  const { requestId: _, ...result } = await client.reloadDaemonConfig();
  return result;
}

test("without an option the tools are on", async () => {
  await withDaemon([], {}, async (client, daemon) => {
    expect(await switches(client)).toEqual({ served: true, forAgents: true, tools: true });
    expect(await agentHasTools(client, daemon)).toBe(true);
    expect(await new Tools(url(daemon)).status()).not.toBe(404);
  });
}, 30_000);

test("--no-mcp turns the tools off for everybody, and a client cannot turn them on", async () => {
  await withDaemon(["--no-mcp"], { tools: { enabled: true } }, async (client, daemon) => {
    expect(await switches(client)).toEqual({ served: false, forAgents: false, tools: false });
    expect(await agentHasTools(client, daemon)).toBe(false);
    const status = await new Tools(url(daemon)).status();
    await client.patchDaemonConfig({ tools: { enabled: true } });
    expect(await switches(client)).toEqual({ served: false, forAgents: true, tools: true });
    expect(await agentHasTools(client, daemon)).toBe(false);
    expect(await new Tools(url(daemon)).status()).toBe(status);
    expect(await changeFile(client, daemon, { mcp: { enabled: true } })).toEqual({
      appliedPaths: [],
      overrideControlledPaths: ["daemon.mcp.enabled"],
      restartRequiredPaths: [],
    });
    expect(await switches(client)).toEqual({ served: false, forAgents: false, tools: false });
  });
}, 30_000);

test("--no-inject-mcp keeps the tools from agents until a client turns them on", async () => {
  await withDaemon(["--no-inject-mcp"], { tools: { enabled: true } }, async (client, daemon) => {
    expect(await switches(client)).toEqual({ served: true, forAgents: false, tools: false });
    expect(await agentHasTools(client, daemon)).toBe(false);
    await client.patchDaemonConfig({ tools: { enabled: true } });
    expect(await switches(client)).toEqual({ served: true, forAgents: true, tools: true });
    expect(await agentHasTools(client, daemon)).toBe(true);
    expect(await changeFile(client, daemon, { mcp: { injectIntoAgents: true } })).toEqual({
      appliedPaths: [],
      overrideControlledPaths: ["daemon.mcp.injectIntoAgents"],
      restartRequiredPaths: [],
    });
    expect(await switches(client)).toEqual({ served: true, forAgents: false, tools: false });
  });
}, 30_000);

test("the newer setting counts more than the older ones", async () => {
  await withDaemon([], { tools: { enabled: true }, mcp: { enabled: false } }, async (client, daemon) => {
    expect(await switches(client)).toEqual({ served: true, forAgents: true, tools: true });
    expect(await agentHasTools(client, daemon)).toBe(true);
  });
}, 30_000);
