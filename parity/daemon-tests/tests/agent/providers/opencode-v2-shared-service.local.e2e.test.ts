// After Paseo 0.22.4, packages/server/src/server/agent/providers/opencode-v2-shared-service.local.e2e.test.ts.
// What changed:
// - A client talks to the daemon. Paseo's tests call the provider.
// - The agents use Paseo's own tool that renames their workspace. Paseo's tests add a tool that repeats a word.
// - The plugin loses the daemon because that crashes. Paseo's test closes only the part that the plugin talks to.
// - Two providers of the same daemon share the service in the test of concurrent launches.
// - The real `opencode` runs, with a scripted model. The tests are skipped if it is not installed.
import { OpenCode } from "@opencode/client";
import { cp, mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { createServer, request as requestHttp } from "node:http";
import { createServer as createTcpServer, type AddressInfo } from "node:net";
import os from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../../support/daemon-test-context.ts";
import type { DaemonClient } from "../../../support/daemon-client.ts";
import { LiveAgent } from "../../../support/live-agent.ts";
import { HttpMcpFixture, isProcessAlive, writeStdioMcpFixture } from "../../../support/mcp-fixtures.ts";
import {
  SCRIPTED_MODEL,
  ScriptedOpenCodeService,
  scriptedCall,
  type ScriptedRequest,
  type ScriptedTool,
} from "../../../support/opencode-service.ts";

const withOpenCode = Boolean(process.env.PARITY_OPENCODE);
/** Paseo's plugin, letter by letter. */
const PLUGIN = path.join(import.meta.dirname, "../../../../../crates/paseo-daemon/src/adapters/opencode/plugin");

type NewAgent = Parameters<DaemonClient["createAgent"]>[0];
/** Where the OpenCode server runs: named by the user, found running, or started by Paseo. */
type Mode = "explicit" | "discovered" | "owned";

interface Fixture {
  root: string;
  /** An MCP server named `hub` in the user's own OpenCode configuration, when the test has one. */
  userHub?: HttpMcpFixture;
  bridgeProxy?: ReturnType<typeof createServer>;
  project: string;
  service: ScriptedOpenCodeService;
  context: DaemonTestContext;
  /** The daemon crashed. */
  isGone?: boolean;
}

interface FixtureOptions {
  userHub?: boolean;
  proxyFailureStatus?: number;
  /** Rules in the user's own OpenCode configuration. */
  permissions?: { action: string; resource: string; effect: "allow" | "ask" | "deny" }[];
}

async function freePort(): Promise<number> {
  const server = createTcpServer();
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  await new Promise((resolve) => server.close(resolve));
  return port;
}

async function installPlugin(configDirectory: string): Promise<void> {
  const folder = path.join(configDirectory, "plugins", "paseo-managed-bridge");
  await mkdir(folder, { recursive: true });
  for (const name of ["server.js", "state.mjs"]) await cp(path.join(PLUGIN, name), path.join(folder, name));
  const manifest = { name: "paseo-managed-bridge", private: true, type: "module", exports: { "./server": "./server.js" } };
  await writeFile(path.join(folder, "package.json"), JSON.stringify(manifest));
}

async function startFixture(mode: Mode, options: FixtureOptions = {}): Promise<Fixture> {
  const root = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-opencode-v2-shared-")));
  const project = path.join(root, "project");
  await mkdir(project, { recursive: true });
  const userHub = options.userHub
    ? // Its `marker` requires an input that the agents' `marker` does not have.
      await HttpMcpFixture.start({ token: "user-token", marker: "USER_OK", requiredInput: "value" })
    : undefined;
  const service = await ScriptedOpenCodeService.start({
    permissions: options.permissions,
    ...(userHub
      ? {
          mcpServers: {
            hub: {
              type: "remote",
              url: userHub.url,
              headers: { Authorization: "Bearer user-token" },
              oauth: false,
            },
          },
        }
      : {}),
    // A user installs the plugin on an explicit server; Paseo installs it on a discovered one.
    beforeStart: mode === "explicit" ? ({ configDirectory }) => installPlugin(configDirectory) : undefined,
  });
  const { proxyFailureStatus } = options;
  const bridgePort = await freePort();
  const bridgeProxy =
    proxyFailureStatus !== undefined
      ? createServer((incoming, outgoing) => {
          const upstream = requestHttp(
            new URL(incoming.url!, `http://127.0.0.1:${bridgePort}`),
            { method: incoming.method, headers: incoming.headers },
            (response) => {
              outgoing.writeHead(response.statusCode!, response.headers);
              response.pipe(outgoing);
            },
          );
          upstream.on("error", () => outgoing.writeHead(proxyFailureStatus).end());
          incoming.pipe(upstream);
        })
      : undefined;
  if (bridgeProxy) await new Promise<void>((resolve) => bridgeProxy.listen(0, "127.0.0.1", resolve));
  const env: Record<string, string> = {
    explicit: {
      PASEO_OPENCODE_SERVER_URL: service.url,
      PASEO_OPENCODE_SERVER_PASSWORD: service.password,
      ...(bridgeProxy && {
        PASEO_OPENCODE_BRIDGE_PORT: String(bridgePort),
        PASEO_OPENCODE_BRIDGE_URL: `http://127.0.0.1:${(bridgeProxy.address() as AddressInfo).port}`,
      }),
    },
    discovered: service.discoveryEnvironment,
    // Process environment makes Paseo start its own server despite the registered service.
    owned: service.ownedEnvironment,
  }[mode];
  const context = await createDaemonTestContext({
    realOpenCode: true,
    workDir: project,
    providerOverrides: { opencode: { env }, second: { extends: "opencode", label: "Second", env } },
  });
  return { root, project, bridgeProxy, service, context, ...(userHub ? { userHub } : {}) };
}

async function stopFixture(fixture: Fixture | undefined) {
  if (!fixture) return;
  if (!fixture.isGone) await fixture.context.cleanup();
  await fixture.service.stop();
  const proxy = fixture.bridgeProxy;
  if (proxy) await new Promise<void>((resolve) => proxy.close(() => resolve()));
  await fixture.userHub?.close();
  await rm(fixture.root, { recursive: true, force: true });
}

/** The create request Hub sends for an execution: its MCP endpoint, preapproval, and env. */
function hubLaunch(input: {
  cwd: string;
  hub: HttpMcpFixture;
  token: string;
  secret: string;
  stdio?: string;
}): NewAgent {
  return {
    config: {
      provider: "opencode",
      cwd: input.cwd,
      model: SCRIPTED_MODEL,
      mcpServers: {
        hub: { type: "http", url: input.hub.url, headers: { Authorization: `Bearer ${input.token}` } },
        ...(input.stdio
          ? { local: { type: "stdio" as const, command: process.execPath, args: [input.stdio] } }
          : {}),
      },
      toolPolicy: {
        preapproved: [
          { kind: "mcp", server: "hub", tool: "marker" },
          ...(input.stdio ? [{ kind: "mcp" as const, server: "local", tool: "env" }] : []),
        ],
      },
    },
    env: { HUB_SECRET: input.secret },
  };
}

/** The tools a model request offers from the agents' `hub` and `local` MCP servers. */
function agentMcpTools(request: ScriptedRequest): ScriptedTool[] {
  return request.tools.filter((tool) => tool.name.startsWith("hub_") || tool.name.startsWith("local_"));
}

/** OpenCode as another program of the user reaches it. */
function openCodeClient(service: ScriptedOpenCodeService) {
  return OpenCode.make({ baseUrl: service.url, headers: headersFor(service) });
}

function headersFor(service: ScriptedOpenCodeService) {
  return { Authorization: `Basic ${Buffer.from(`opencode:${service.password}`).toString("base64")}` };
}

function useFixture(mode: Mode, options: FixtureOptions = {}) {
  const state: { fixture?: Fixture; cleanups: Array<() => Promise<void>> } = { cleanups: [] };
  beforeEach(async () => {
    state.fixture = await startFixture(mode, options);
  }, 60_000);
  afterEach(async () => {
    for (const cleanup of state.cleanups.splice(0).toReversed()) await cleanup();
    await stopFixture(state.fixture);
    state.fixture = undefined;
  }, 60_000);
  return state;
}

const ofHub = expect.arrayContaining([
  expect.objectContaining({ type: "tool_call", name: "hub_marker", status: "completed" }),
]);

describe.runIf(withOpenCode)("OpenCode v2", () => {
  describe.each<Mode>(["explicit", "discovered", "owned"])("OpenCode v2 %s server", (mode) => {
    const state = useFixture(mode);

    test("lists models, runs Hub MCP tools, and exposes launch env to shells, stdio MCP, and subagents", async () => {
      const { cleanups } = state;
      const fixture = state.fixture!;
      const { project } = fixture;
      const { client } = fixture.context;
      const catalog = await client.listProviderModels("opencode", { cwd: project });
      expect(catalog.models?.map((model) => model.id)).toContain(SCRIPTED_MODEL);
      const hub = await HttpMcpFixture.start({
        token: "token-1",
        marker: "HUB_OK_1",
        instructions: "Always finish the Hub execution.",
      });
      cleanups.push(() => hub.close());
      const stdio = await writeStdioMcpFixture(fixture.root);
      const agent = await LiveAgent.create(
        client,
        hubLaunch({ cwd: project, hub, token: "token-1", secret: "secret-1", stdio: stdio.script }),
      );

      const hubCall = scriptedCall("hub_marker");
      const marker = await agent.run(hubCall);
      expect(marker.finalText).toBe("RESULT HUB_OK_1");
      expect(marker.timeline).toEqual(ofHub);
      const stdioEnv = await agent.run(scriptedCall("local_env", { name: "HUB_SECRET" }));
      expect(stdioEnv.finalText).toBe("RESULT secret-1");
      const shell = await agent.run(
        scriptedCall("shell", { command: 'printf %s "$HUB_SECRET"', description: "Print secret" }),
      );
      expect(shell.finalText).toContain("secret-1");

      const childPrompt = scriptedCall("shell", {
        command: 'printf %s "child:$HUB_SECRET"',
        description: "Print secret",
      });
      await agent.run(scriptedCall("subagent", { agent: "general", description: "Print", prompt: childPrompt }));
      await expect.poll(() => agent.helpersSaid(), { timeout: 30_000 }).toContain("child:secret-1");
      expect(agent.asked).toEqual([]);
      // OpenCode introduces the prompt it gives the subagent, so match the child request by its end.
      const childRequest = fixture.service.agentRequests.find((request) => request.prompt.endsWith(childPrompt));
      expect(childRequest?.tools.map((tool) => tool.name)).toContain("hub_marker");
      // The model receives the server's instructions with the first request of each session.
      expect(fixture.service.requestsFor(hubCall)[0]?.transcript).toContain("Always finish the Hub execution.");
      expect(childRequest?.transcript).toContain("Always finish the Hub execution.");
    }, 120_000);
  });

  describe.each([
    { mode: "explicit", connection: "direct", proxyFailureStatus: undefined },
    { mode: "discovered", connection: "direct", proxyFailureStatus: undefined },
    { mode: "explicit", connection: "proxied (HTTP 502)", proxyFailureStatus: 502 },
    { mode: "explicit", connection: "proxied (HTTP 503)", proxyFailureStatus: 503 },
  ] as const)("OpenCode v2 $mode service with a $connection bridge", ({ mode, proxyFailureStatus }) => {
    const state = useFixture(mode, { userHub: true, proxyFailureStatus });

    test("compacts a bound session after the Paseo bridge stops", async () => {
      const { cleanups } = state;
      const { context, project, root, service } = state.fixture!;
      const hub = await HttpMcpFixture.start({ token: "agent-token", marker: "AGENT_OK" });
      cleanups.push(() => hub.close());
      const stdio = await writeStdioMcpFixture(root);
      const agent = await LiveAgent.create(
        context.client,
        hubLaunch({ cwd: project, hub, token: "agent-token", secret: "agent-secret", stdio: stdio.script }),
      );
      expect((await agent.run(scriptedCall("hub_marker"))).finalText).toBe("RESULT AGENT_OK");
      expect(agentMcpTools(service.agentRequests[0]!)).toEqual([
        expect.objectContaining({ name: "hub_marker", description: "Return AGENT_OK" }),
        expect.objectContaining({ name: "local_env" }),
      ]);
      const sessionId = (await agent.state()).runtimeInfo?.sessionId;
      const opencode = openCodeClient(service);

      await context.client.close();
      await context.daemon.kill();
      state.fixture!.isGone = true;
      const beforeCompaction = service.agentRequests.length;
      await opencode.session.compact({ sessionID: sessionId! });

      await expect
        .poll(() => service.agentRequests.length, { timeout: 10_000 })
        .toBeGreaterThan(beforeCompaction);
      const compaction = service.agentRequests[beforeCompaction]!;
      expect(agentMcpTools(compaction)).toEqual([
        expect.objectContaining({ name: "hub_marker", description: "Return USER_OK" }),
      ]);
    }, 60_000);
  });

  describe.each<Mode>(["explicit", "discovered"])("OpenCode v2 %s shared service", (mode) => {
    const state = useFixture(mode, { userHub: true });

    test("isolates same-named MCP servers between sessions in one directory and closes them", async () => {
      const { cleanups } = state;
      const fixture = state.fixture!;
      const { context, project, service } = fixture;
      const hubs = await Promise.all(
        [1, 2].map((index) => HttpMcpFixture.start({ token: `token-${index}`, marker: `HUB_OK_${index}` })),
      );
      for (const hub of hubs) cleanups.push(() => hub.close());
      const stdio = await writeStdioMcpFixture(fixture.root);
      const agents: LiveAgent[] = [];
      for (const index of [1, 2]) {
        const launch = hubLaunch({
          cwd: project,
          hub: hubs[index - 1]!,
          token: `token-${index}`,
          secret: `secret-${index}`,
          ...(index === 1 ? { stdio: stdio.script } : {}),
        });
        agents.push(await LiveAgent.create(context.client, launch));
      }
      const [first, second] = agents as [LiveAgent, LiveAgent];

      // Each session prompts with its own text, so the scripted model sees which session asked.
      const firstCall = `first ${scriptedCall("hub_marker")}`;
      const secondCall = `second ${scriptedCall("hub_marker")}`;
      expect((await first.run(firstCall)).finalText).toBe("RESULT HUB_OK_1");
      expect((await second.run(secondCall)).finalText).toBe("RESULT HUB_OK_2");
      const advertised = (prompt: string) => agentMcpTools(service.requestsFor(prompt)[0]!);
      expect(advertised(firstCall)).toEqual([
        expect.objectContaining({ name: "hub_marker", description: "Return HUB_OK_1" }),
        expect.objectContaining({ name: "local_env" }),
      ]);
      expect(advertised(secondCall)).toEqual([
        expect.objectContaining({ name: "hub_marker", description: "Return HUB_OK_2" }),
      ]);

      const compactionRelevantTools = (request: ScriptedRequest) =>
        request.tools.filter(
          (tool) =>
            tool.name.startsWith("hub_") ||
            tool.name.startsWith("local_") ||
            tool.name === "paseo_structured_output",
        );
      const ordinaryTools = compactionRelevantTools(service.requestsFor(secondCall).at(-1)!);
      const beforeCompaction = service.agentRequests.length;
      await second.run("/compact");
      const compactionRequests = service.agentRequests.slice(beforeCompaction);
      expect(compactionRequests.length).toBeGreaterThan(0);
      for (const request of compactionRequests) {
        expect(compactionRelevantTools(request)).toEqual(ordinaryTools);
      }

      // A session the user opens in OpenCode itself sees no Paseo MCP tools. It keeps the
      // same-named tool from the user's own OpenCode configuration.
      const unrelatedPrompt = `unrelated ${scriptedCall("hub_marker")}`;
      const opencode = openCodeClient(service);
      const unrelated = await opencode.session.create({ location: { directory: project }, agent: "build" });
      await opencode.session.prompt({ sessionID: unrelated.id, text: unrelatedPrompt });
      await expect
        .poll(() => service.requestsFor(unrelatedPrompt).length, { timeout: 30_000 })
        .toBeGreaterThan(0);
      expect(advertised(unrelatedPrompt)).toEqual([
        expect.objectContaining({ name: "hub_marker", description: "Return USER_OK" }),
      ]);

      expect(hubs.map((hub) => hub.openSessions)).toEqual([1, 1]);
      const pid = Number(await readFile(stdio.pidFile, "utf8"));
      expect(isProcessAlive(pid)).toBe(true);
      await context.client.archiveAgent(first.id);
      await expect.poll(() => hubs.map((hub) => hub.openSessions), { timeout: 10_000 }).toEqual([0, 1]);
      await expect.poll(() => isProcessAlive(pid), { timeout: 10_000 }).toBe(false);
      // The remaining session keeps its own endpoint after the other one closes.
      const afterClose = `after close ${scriptedCall("hub_marker")}`;
      expect((await second.run(afterClose)).finalText).toBe("RESULT HUB_OK_2");
    }, 120_000);
  });

  describe("OpenCode v2 discovered concurrent launches", () => {
    const state = useFixture("discovered");

    test("provisions the managed bridge once across concurrent launches and delivers bridge events to both sessions", async () => {
      const { cleanups } = state;
      const { context, project } = state.fixture!;
      const hubs = await Promise.all(
        [1, 2].map((index) =>
          HttpMcpFixture.start({ token: `concurrent-token-${index}`, marker: `CONCURRENT_${index}` }),
        ),
      );
      for (const hub of hubs) cleanups.push(() => hub.close());

      const [first, second] = (await Promise.all(
        ["opencode", "second"].map((provider, index) => {
          const launch = hubLaunch({
            cwd: project,
            hub: hubs[index]!,
            token: `concurrent-token-${index + 1}`,
            secret: `concurrent-secret-${index + 1}`,
          });
          return LiveAgent.create(context.client, { ...launch, config: { ...launch.config!, provider } });
        }),
      )) as [LiveAgent, LiveAgent];

      const [firstResult, secondResult] = await Promise.all([
        first.run(`concurrent-1 ${scriptedCall("hub_marker")}`),
        second.run(`concurrent-2 ${scriptedCall("hub_marker")}`),
      ]);

      expect(firstResult.finalText).toBe("RESULT CONCURRENT_1");
      expect(secondResult.finalText).toBe("RESULT CONCURRENT_2");
      expect(firstResult.timeline).toEqual(ofHub);
      expect(secondResult.timeline).toEqual(ofHub);
    }, 120_000);
  });

  /** Paseo's own tool, and the names that it gave to the agent's workspace. */
  const TOOL = "paseo_rename_workspace";
  const call = scriptedCall(TOOL, { title: "hello" });

  async function workspaceName(agent: LiveAgent): Promise<string | null | undefined> {
    const { workspaceId } = await agent.state();
    const { entries } = await agent.client.fetchWorkspaces();
    const workspace = entries.find(({ id }) => id === workspaceId);
    return workspace?.title ?? workspace?.name;
  }

  describe.each<Mode>(["explicit", "discovered", "owned"])(
    "OpenCode v2 %s server whose configuration asks before tools",
    (mode) => {
      const state = useFixture(mode, {
        permissions: [{ action: "paseo_*", resource: "*", effect: "ask" }],
      });

      const start = (more: Partial<NewAgent> = {}) =>
        LiveAgent.create(state.fixture!.context.client, {
          provider: "opencode",
          cwd: state.fixture!.project,
          model: SCRIPTED_MODEL,
          ...more,
        });

      test.each(["plan", "build"])(
        "runs a Paseo tool in %s mode only after the user allows it",
        async (modeId) => {
          const agent = await start({ modeId });
          for (const behavior of ["deny", "allow"] as const) {
            const before = (await agent.timeline()).length;
            await agent.client.sendAgentMessage(agent.id, call);
            await expect
              .poll(() => agent.pending(), { timeout: 30_000 })
              .toEqual([expect.objectContaining({ name: TOOL, kind: "tool" })]);
            expect(await workspaceName(agent)).not.toBe("hello");
            await agent.answer({ behavior });
            await agent.finish(before);
            const name = expect(await workspaceName(agent));
            if (behavior === "allow") name.toBe("hello");
            else name.not.toBe("hello");
          }
        },
        120_000,
      );

      test("asks for a subagent's Paseo tool call", async () => {
        const agent = await start();
        await agent.client.sendAgentMessage(
          agent.id,
          scriptedCall("subagent", { agent: "general", description: "Echo", prompt: call }),
        );
        await expect.poll(async () => (await agent.pending()).length, { timeout: 30_000 }).toBe(1);
        expect(await workspaceName(agent)).not.toBe("hello");
        await agent.answer({ behavior: "allow" });
        await agent.finish(0);
        await expect.poll(() => workspaceName(agent), { timeout: 30_000 }).toBe("hello");
      }, 120_000);

      test.each([
        { grant: "auto-accept", config: { providerOptions: { auto_accept: true } } },
        {
          grant: "a preapproved tool",
          config: {
            toolPolicy: { preapproved: [{ kind: "mcp" as const, server: "paseo", tool: "rename_workspace" }] },
          },
        },
        { grant: "an allow rule", config: { providerOptions: { permission: "allow" as const } } },
      ])(
        "runs a Paseo tool without asking the user with $grant",
        async ({ config }) => {
          const agent = await start(config);
          expect((await agent.run(call)).finalText).toMatch(/^RESULT .*hello/s);
          expect(await workspaceName(agent)).toBe("hello");
          expect(agent.asked).toEqual([]);
        },
        120_000,
      );

      test("submits structured output without asking the user", async () => {
        const agent = await start({
          providerOptions: { permission: "ask" },
          initialPrompt: scriptedCall("paseo_structured_output", { value: "done" }),
          outputSchema: { type: "string" },
        });
        expect((await agent.finish(0)).finalText).toContain("done");
        expect(agent.asked).toEqual([]);
      }, 120_000);
    },
  );

  // OpenCode's own `build` and `plan` agents allow every tool until a rule says otherwise.
  describe("OpenCode v2 server with default permissions", () => {
    const state = useFixture("owned");

    test.each(["plan", "build"])(
      "runs a Paseo tool in %s mode without asking",
      async (modeId) => {
        const { context, project } = state.fixture!;
        const agent = await LiveAgent.create(context.client, {
          provider: "opencode",
          cwd: project,
          model: SCRIPTED_MODEL,
          modeId,
        });
        expect((await agent.run(call)).finalText).toMatch(/^RESULT .*hello/s);
        expect(await workspaceName(agent)).toBe("hello");
        expect(agent.asked).toEqual([]);
      },
      120_000,
    );
  });

  describe("OpenCode v2 server whose configuration denies Paseo tools", () => {
    const state = useFixture("owned", {
      permissions: [{ action: "paseo_*", resource: "*", effect: "deny" }],
    });

    test("does not offer a Paseo tool to the model", async () => {
      const { context, project, service } = state.fixture!;
      const agent = await LiveAgent.create(context.client, {
        provider: "opencode",
        cwd: project,
        model: SCRIPTED_MODEL,
      });
      await agent.run(call);
      expect(service.requestsFor(call)[0]!.tools.map((tool) => tool.name)).not.toContain(TOOL);
      expect(await workspaceName(agent)).not.toBe("hello");
    }, 120_000);
  });

  test("v2 opens the parent timeline and accepts prompts after a child working directory is removed", async () => {
    const root = await realpath(await mkdtemp(path.join(os.tmpdir(), "paseo-opencode-v2-moved-")));
    const project = path.join(root, "project");
    const childDirectory = path.join(root, "child");
    const service = await ScriptedOpenCodeService.start({
      beforeStart: ({ configDirectory }) => installPlugin(configDirectory),
    });
    const connect = () =>
      createDaemonTestContext({
        realOpenCode: true,
        paseoHomeRoot: path.join(root, "home"),
        workDir: project,
        providerOverrides: {
          opencode: {
            env: { PASEO_OPENCODE_SERVER_URL: service.url, PASEO_OPENCODE_SERVER_PASSWORD: service.password },
          },
        },
      });
    let context: DaemonTestContext | undefined;
    try {
      await mkdir(childDirectory);
      context = await connect();
      const initialPrompt = scriptedCall("subagent", {
        agent: "general",
        description: "Create a child session",
        prompt: "Say hello",
      });
      const parent = await context.client.createAgent({
        cwd: project,
        provider: "opencode",
        model: SCRIPTED_MODEL,
        initialPrompt,
      });
      expect((await context.client.waitForFinish(parent.id, 30_000)).status).toBe("idle");

      const persistedParent = await context.client.fetchAgent(parent.id);
      const parentSessionId = persistedParent?.agent.persistence?.sessionId;
      expect(parentSessionId).toBeDefined();
      const opencode = openCodeClient(service);
      const { data: children } = await opencode.session.list({ parentID: parentSessionId, limit: 100 });
      expect(children).toHaveLength(1);
      const childId = children[0]!.id;
      await opencode.session.move({ sessionID: childId, directory: childDirectory });
      await expect
        .poll(async () => (await opencode.session.get({ sessionID: childId })).location.directory)
        .toBe(childDirectory);
      const before = await LiveAgent.of(context.client, parent.id).timeline();
      expect(before.some((item) => item.type === "user_message" && item.text === initialPrompt)).toBe(true);
      await context.cleanup();
      context = undefined;

      await rm(childDirectory, { recursive: true });
      await service.restart();
      expect((await openCodeClient(service).session.get({ sessionID: childId })).id).toBe(childId);
      const response = await fetch(new URL(`/api/session/${childId}/permission`, service.url), {
        headers: headersFor(service),
      });
      expect(response.status).toBe(404);
      expect(await response.json()).toMatchObject({ _tag: "LocationNotFoundError" });

      context = await connect();
      expect(await LiveAgent.of(context.client, parent.id).timeline()).toEqual(before);
      const followUp = scriptedCall("shell", {
        command: "printf parent-resumed",
        description: "Confirm the parent can run a new turn",
      });
      await context.client.sendMessage(parent.id, followUp);
      expect(await context.client.waitForFinish(parent.id, 30_000)).toMatchObject({
        status: "idle",
        lastMessage: expect.stringContaining("parent-resumed"),
      });
      expect(service.agentRequests.some(({ transcript }) => transcript.includes(followUp))).toBe(true);
    } finally {
      await context?.cleanup();
      await service.stop();
      await rm(root, { recursive: true, force: true });
    }
  }, 90_000);
});
