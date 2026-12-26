// What clients can ask about providers before there is an agent, and requests that a daemon only refuses.
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeAll(async () => {
  const missing = { extends: "acp", label: "Missing", command: ["/nowhere/agent"] };
  const off = { ...missing, label: "Off", enabled: false };
  ctx = await createDaemonTestContext({ claude: true, providerOverrides: { missing, off } });
});

afterAll(() => ctx?.cleanup());

interface Draft {
  provider: string;
  cwd?: string;
  model?: string;
  providerOptions?: Record<string, unknown>;
  featureValues?: Record<string, unknown>;
}

/** The two answers, in the newer and the older form. */
async function ask(draft: Draft) {
  const config = { cwd: ctx.daemon.workDir, ...draft };
  const { controls, options, error } = await ctx.client.listProviderControls(config);
  const older = await ctx.client.listProviderFeatures(config);
  expect(older.error).toBe(error);
  return { controls, options, error, features: older.features };
}

const nothing = { controls: [], options: {}, error: null, features: [] };
const refused = (error: string) => ({ error, controls: undefined, options: undefined, features: undefined });
const missing = "Provider 'missing' is not available. Please ensure the CLI is installed.";

test("says which providers are installed", async () => {
  const { providers, error } = await ctx.client.listAvailableProviders();
  expect(error).toBeNull();
  const found = Object.fromEntries(providers.map((entry) => [entry.provider, entry]));
  expect(found.claude).toEqual({ provider: "claude", available: true, error: null });
  // Its stand-in starts, but says no version.
  expect(found.antigravity).toEqual({ provider: "antigravity", available: false, error: null });
  expect(found.missing).toEqual({ provider: "missing", available: false, error: null });
  expect(found).not.toHaveProperty("off");
});

describe("the settings of an agent that does not exist yet", () => {
  test("depend on the model, and have the values from the client", async () => {
    expect(await ask({ provider: "claude" })).toEqual(nothing);
    const model = "claude-opus-4-8";
    const { controls, options, features } = await ask({ provider: "claude", model, featureValues: { fast_mode: true } });
    expect(options).toEqual({ fast_mode: true });
    expect(controls!.map(({ type, key }) => [type, key])).toEqual([["toggle", "fast_mode"], ["toggle", "ultracode"]]);
    expect(features!.map(({ id, value }) => [id, value])).toEqual([["fast_mode", true], ["ultracode", false]]);
    const both = { featureValues: { fast_mode: true }, providerOptions: { fast_mode: false } };
    expect(await ask({ provider: "claude", model, ...both })).toMatchObject({ options: { fast_mode: false } });
  });

  test("can be a choice", async () => {
    expect(await ask({ provider: "codex" })).toEqual(nothing);
    const { controls, features } = await ask({ provider: "codex", model: "gpt-5.4" });
    const choices = [{ value: "default", label: "Normal" }, { value: "flex", label: "Flex" }];
    expect(controls).toEqual([
      expect.objectContaining({ type: "select", key: "service_tier", defaultValue: "default", choices }),
    ]);
    const options = [{ id: "default", label: "Normal", isDefault: true }, { id: "flex", label: "Flex" }];
    expect(features).toEqual([
      expect.objectContaining({ type: "select", id: "service_tier", value: "default", options }),
    ]);
  });

  test("are not there without the provider or the folder", async () => {
    expect(await ask({ provider: "missing" })).toEqual(refused(missing));
    expect(await ask({ provider: "missing", model: "a" })).toEqual(refused(missing));
    expect(await ask({ provider: "off", model: "a" })).toEqual(refused("No client registered for provider 'off'"));
    expect(await ask({ provider: "nobody" })).toEqual(refused("No client registered for provider 'nobody'"));
    const nowhere = refused("Working directory does not exist: /nowhere");
    expect(await ask({ provider: "claude", cwd: "/nowhere" })).toEqual(nowhere);
    const wrong = refused("Invalid providerOptions for 'claude': providerOptions: Unrecognized key: \"nonsense\"");
    const model = "claude-opus-4-8";
    expect(await ask({ provider: "claude", model, providerOptions: { nonsense: 1 } })).toEqual(wrong);
  });
});

test("only plugins can add to a conversation", async () => {
  const item = { type: "plugin" as const, id: "a", kind: "a.b", version: 1, data: {} };
  const added = ctx.client.appendAgentTimelineItem("nobody", item);
  await expect(added).rejects.toThrow("Only plugin sessions can append plugin timeline items");
});

test("the desktop app opens editors, not the daemon", async () => {
  const error = "Editor opening moved to the desktop app and is no longer supported by the daemon";
  const raw = ctx.client as unknown as { sendSessionMessageStrict(message: object): void };
  const answers: unknown[] = [];
  const stop = ctx.client.subscribeRawMessages((message) => {
    if (message.type.includes("editor")) answers.push(message);
  });
  raw.sendSessionMessageStrict({ type: "list_available_editors_request", requestId: "1" });
  raw.sendSessionMessageStrict({ type: "open_in_editor_request", requestId: "2", editorId: "vscode", path: "/tmp" });
  await expect.poll(() => answers).toEqual([
    { type: "list_available_editors_response", payload: { requestId: "1", editors: [], error } },
    { type: "open_in_editor_response", payload: { requestId: "2", error } },
  ]);
  stop();
});
