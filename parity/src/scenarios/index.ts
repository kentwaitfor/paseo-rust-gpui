import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import type { World } from "../world.ts";

export interface Scenario {
  name: string;
  /** Extra daemon environment for this scenario. */
  env?: Record<string, string>;
  run(world: World): Promise<void>;
}

/**
 * The stock mock reply stops after two seconds of wall clock, so its length depends on how busy
 * the machine is. A fixed text sent at a fixed pace keeps the content the same in every run.
 */
const REPLY = [
  "## Reply",
  "This text is the same in every run, so any change in it is a real difference.",
  "- first point\n- second point with `code` and **bold**",
  "```ts\nconst answer = 42;\n```",
  "It ends here, after an accent (café) and an emoji (🙂).",
].join("\n\n");
const FIXED_REPLY = { mockStreamingAssistantResponse: REPLY, mockStreamingAssistantIntervalMs: 20 };

function must<T>(value: T | null | undefined, what: string): T {
  if (value === null || value === undefined) throw new Error(`Scenario setup failed: no ${what}`);
  return value;
}

function expectEqual(actual: unknown, wanted: unknown, what: string): void {
  if (actual !== wanted) throw new Error(`${what}: expected ${String(wanted)}, got ${String(actual)}`);
}

async function openProject(client: DaemonClient, world: World): Promise<string> {
  await client.fetchAgents({ subscribe: {} });
  return must((await client.openProject(world.repo)).workspace, "workspace").id;
}

/** Creates an idle agent and follows its live timeline, so no part of a turn is missed. */
async function createAgent(
  client: DaemonClient,
  world: World,
  workspaceId: string,
  options: { fixedReply?: boolean } = {},
): Promise<string> {
  const agent = await client.createAgent({
    provider: "mock",
    cwd: world.repo,
    workspaceId,
    title: "Parity agent",
    modeId: "load-test",
    model: "e2e-fast-stream",
    ...(options.fixedReply === false ? {} : { providerOptions: FIXED_REPLY }),
  });
  await client.observeTimeline([agent.id]).ready;
  return agent.id;
}

async function finish(client: DaemonClient, agentId: string, status: string): Promise<void> {
  expectEqual((await client.waitForFinish(agentId, 20_000)).status, status, "Agent finish status");
}

async function until(check: () => boolean, what: string): Promise<void> {
  const deadline = Date.now() + 10_000;
  while (!check()) {
    if (Date.now() > deadline) throw new Error(`Timed out waiting for ${what}`);
    await delay(5);
  }
}

/** Waits for a daemon message, so a scenario moves on for a reason and not after a pause. */
function watch(client: DaemonClient, match: (message: any) => boolean): () => boolean {
  let seen = false;
  client.subscribeRawMessages((message) => {
    if (match(message)) seen = true;
  });
  return () => seen;
}

function toolCallRunning(client: DaemonClient): () => boolean {
  return watch(
    client,
    (m) =>
      m.type === "agent_stream" &&
      m.payload.event.item?.type === "tool_call" &&
      m.payload.event.item.status === "running",
  );
}

async function pendingPermission(client: DaemonClient, agentId: string): Promise<any> {
  const result = await client.waitForFinish(agentId, 20_000);
  expectEqual(result.status, "permission", "Agent finish status");
  return must(result.final?.pendingPermissions?.[0], "pending permission");
}

export const scenarios: Scenario[] = [
  {
    name: "01-connect",
    env: { PASEO_PASSWORD: "parity-password" },
    async run(world) {
      for (const [password, reason] of [
        [undefined, "password_required"],
        ["wrong-password", "incorrect_password"],
      ] as const) {
        const client = world.client(password ? { password } : {});
        const refused = await client.connect().then(
          () => false,
          () => true,
        );
        expectEqual(refused, true, "Connection refused");
        expectEqual(client.authFailureReason, reason, "Refusal reason");
        await client.close();
      }
      const client = await world.connect({ password: "parity-password" });
      await client.fetchAgents({ subscribe: {} });
    },
  },
  {
    name: "02-open-project",
    async run(world) {
      const client = await world.connect();
      await openProject(client, world);
      await client.openProject(world.repo);
      await client.openProject(path.join(world.root, "missing")).catch(() => undefined);
      const plain = path.join(world.root, "plain");
      await mkdir(plain);
      await client.openProject(plain);
      await client.fetchWorkspaces();
    },
  },
  {
    name: "03-agent-reply",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      const agentId = await createAgent(client, world, workspaceId);
      await client.sendMessage(agentId, "Say hello");
      await finish(client, agentId, "idle");
      await client.fetchAgent(agentId);
      await client.fetchAgentTimeline(agentId, {});
      const toolAgentId = await createAgent(client, world, workspaceId, { fixedReply: false });
      await client.sendMessage(toolAgentId, "Emit 3 tool agent stream updates");
      await finish(client, toolAgentId, "idle");
      await client.fetchAgentTimeline(toolAgentId, {});
    },
  },
  {
    name: "04-stream-reconnect",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      const agentId = await createAgent(client, world, workspaceId);
      const midway = watch(
        client,
        (m) => m.type === "agent_stream" && m.payload.event.item?.type === "assistant_message",
      );
      await client.sendMessage(agentId, "Stream a reply");
      await until(midway, "the first reply text");
      world.recorder.dropConnections();
      await client.close();
      const again = await world.connect();
      await again.fetchAgents({ subscribe: {} });
      await finish(again, agentId, "idle");
      await again.fetchAgentTimeline(agentId, {});
    },
  },
  {
    name: "05-interrupt",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      const agentId = await createAgent(client, world, workspaceId);
      const running = toolCallRunning(client);
      await client.sendMessage(agentId, "Hold a running shell tool call for 60000ms");
      await until(running, "the tool call to start");
      await client.cancelAgent(agentId);
      await finish(client, agentId, "idle");
      await client.fetchAgentTimeline(agentId, {});
    },
  },
  {
    name: "06-message-during-turn",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      for (const activeTurnBehavior of ["steer", "queue", "interrupt"] as const) {
        const agentId = await createAgent(client, world, workspaceId);
        const running = toolCallRunning(client);
        await client.sendMessage(agentId, "Hold a running shell tool call for 1500ms");
        await until(running, "the tool call to start");
        await client.sendMessage(agentId, "Second message", { activeTurnBehavior });
        await finish(client, agentId, "idle");
        await client.fetchAgentTimeline(agentId, {});
      }
    },
  },
  {
    name: "07-failure-recovery",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      const agentId = await createAgent(client, world, workspaceId);
      await client.sendMessage(agentId, "Emit a synthetic turn failure");
      await finish(client, agentId, "error");
      await client.sendMessage(agentId, "Try again");
      await finish(client, agentId, "idle");
      await client.fetchAgentTimeline(agentId, {});
    },
  },
  {
    name: "08-permission",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      for (const behavior of ["allow", "deny"] as const) {
        const agentId = await createAgent(client, world, workspaceId, { fixedReply: false });
        await client.sendMessage(agentId, "Emit a synthetic plan approval");
        const permission = await pendingPermission(client, agentId);
        await client.respondToPermission(agentId, permission.id, { behavior });
        await finish(client, agentId, "idle");
        await client.fetchAgentTimeline(agentId, {});
      }
    },
  },
  {
    name: "09-question",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      const agentId = await createAgent(client, world, workspaceId, { fixedReply: false });
      await client.sendMessage(agentId, "Emit synthetic questions");
      const permission = await pendingPermission(client, agentId);
      // Paseo's own form sends each answer under both the header and the question text.
      const answers: Record<string, string> = {};
      for (const question of permission.input.questions) {
        const answer = question.options[0]?.label ?? "It matches";
        answers[question.header] = answer;
        answers[question.question] = answer;
      }
      await client.respondToPermission(agentId, permission.id, {
        behavior: "allow",
        updatedInput: { ...permission.input, answers },
      });
      await finish(client, agentId, "idle");
      await client.fetchAgentTimeline(agentId, {});
    },
  },
  {
    name: "10-diff",
    async run(world) {
      const client = await world.connect();
      await openProject(client, world);
      await client.getCheckoutStatus(world.repo);
      const changed = watch(
        client,
        (m) => m.type === "checkout_diff_update" && m.payload.files.length === 2,
      );
      await client.observeCheckoutDiff(world.repo, { mode: "uncommitted" }).ready;
      await writeFile(path.join(world.repo, "src", "main.txt"), "one\n2\nthree\nfour\n");
      await writeFile(path.join(world.repo, "new.txt"), "new file\n");
      await until(changed, "the diff update");
      await client.getCheckoutDiff(world.repo, { mode: "uncommitted" });
    },
  },
  {
    name: "11-worktree",
    async run(world) {
      const client = await world.connect();
      await openProject(client, world);
      const created = await client.createWorkspace({
        source: {
          kind: "worktree",
          cwd: world.repo,
          action: "branch-off",
          worktreeSlug: "parity-tree",
          branchName: "parity-branch",
        },
      });
      const workspace = must(created.workspace, `worktree workspace (${created.error})`);
      await client.getPaseoWorktreeList({ cwd: world.repo });
      await client.archiveWorkspace(workspace.id);
      await client.fetchWorkspaces();
      await client.getPaseoWorktreeList({ cwd: world.repo });
    },
  },
  {
    name: "12-terminal",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      const created = await client.createTerminal(world.repo, "parity", undefined, { workspaceId });
      const terminalId = must(created.terminal, "terminal").id;
      const output = (): string =>
        Buffer.concat(
          world.recorder.frames
            .filter((frame) => frame.kind === "binary" && frame.dir === "daemon")
            .map((frame) => Buffer.from(frame.data as string, "base64").subarray(2)),
        ).toString("latin1");
      // Whether the first prompt lands in the restored screen or in live output is a race.
      const observer = await world.observer();
      const promptDeadline = Date.now() + 10_000;
      while (!(await observer.captureTerminal(terminalId)).lines[0]?.startsWith("$")) {
        if (Date.now() > promptDeadline) throw new Error("The shell never showed a prompt");
        await delay(20);
      }
      await observer.close();
      const size = { rows: 24, cols: 80 };
      const first = await client.subscribeTerminal(terminalId, {
        restore: { mode: "visible-snapshot", scrollbackLines: 200, size },
      });
      client.sendTerminalInput(terminalId, { type: "input", data: "printf '\\033[31mred\\033[0m caf\\303\\251\\n'; seq 1 40; echo first-$((1+1))\r" });
      await until(() => output().includes("first-2\r\n$ "), "the first command");
      await client.captureTerminal(terminalId);
      client.sendTerminalInput(terminalId, { type: "resize", rows: 10, cols: 40 });
      client.sendTerminalInput(terminalId, { type: "input", data: "stty size; echo second-$((1+2))\r" });
      await until(() => output().includes("second-3\r\n$ "), "the second command");
      await first.subscription.release();
      await client.subscribeTerminal(terminalId, {
        restore: { mode: "visible-snapshot", scrollbackLines: 200, size: { rows: 10, cols: 40 } },
      });
      await client.captureTerminal(terminalId);
      await client.killTerminal(terminalId);
      await client.listTerminals(world.repo);
    },
  },
  {
    name: "13-daemon-restart",
    async run(world) {
      const client = await world.connect();
      const workspaceId = await openProject(client, world);
      const agentId = await createAgent(client, world, workspaceId);
      await client.sendMessage(agentId, "Before restart");
      await finish(client, agentId, "idle");
      await world.settle();
      await client.close();
      await world.daemon.restart();
      const again = await world.connect();
      await again.fetchAgents({ subscribe: {} });
      await again.fetchWorkspaces();
      await again.fetchAgentTimeline(agentId, {});
      await again.sendMessage(agentId, "After restart");
      await finish(again, agentId, "idle");
      await again.fetchAgentTimeline(agentId, {});
    },
  },
];
