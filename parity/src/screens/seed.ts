import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import type { World } from "../world.ts";

/** IDs of the things the screens show. */
export interface Seeded {
  /** When each agent's turn began, for screens that show how long it has run. */
  startedAt: Record<string, string>;
  finishedAt: string;
  workspaceId: string;
  replyAgentId: string;
  toolsAgentId: string;
  failedAgentId: string;
  planAgentId: string;
  questionAgentId: string;
  /** Only there after `seedApproval`. */
  approvalAgentId?: string;
  terminalId: string;
}

const REPLY = `## What I changed

The parser now keeps **empty lines**, and \`parse()\` returns a list.

- Added a test for blank input
- Removed the old \`trim\` call

\`\`\`ts
export function parse(text: string): string[] {
  return text.split("\\n"); // keeps empty lines
}
\`\`\`

| File | Lines |
| --- | --- |
| parse.ts | 12 |
| parse.test.ts | 30 |

> Nothing else depends on the old behavior.`;

function agentMaker(
  world: World,
  client: DaemonClient,
  workspaceId: string,
  startedAt: Record<string, string>,
) {
  return async (
    title: string,
    prompt: string,
    status: string,
    providerOptions?: Record<string, unknown>,
  ): Promise<string> => {
    const { id } = await client.createAgent({
      provider: "mock",
      cwd: world.repo,
      workspaceId,
      title,
      modeId: "load-test",
      model: "e2e-fast-stream",
      ...(providerOptions ? { providerOptions } : {}),
    });
    await client.sendMessage(id, prompt);
    const result = await client.waitForFinish(id, 20_000);
    if (result.status !== status) throw new Error(`${title}: expected ${status}, got ${result.status}`);
    startedAt[id] = result.final?.activeTurn?.startedAt ?? new Date().toISOString();
    return id;
  };
}

/** Adds an agent that asks before it uses a tool. Every later screen has it in its lists. */
export async function seedApproval(world: World, client: DaemonClient, seeded: Seeded): Promise<void> {
  const agent = agentMaker(world, client, seeded.workspaceId, seeded.startedAt);
  const prompt = "Emit a synthetic permission with long options.";
  seeded.approvalAgentId = await agent("Tool approval", prompt, "permission");
}

/** Fills an empty daemon with one project in every state the screens need. */
export async function seed(world: World, client: DaemonClient): Promise<Seeded> {
  await client.fetchAgents({ subscribe: {} });
  const workspace = (await client.openProject(world.repo)).workspace;
  if (!workspace) throw new Error("The test project did not open");
  const startedAt: Record<string, string> = {};
  const agent = agentMaker(world, client, workspace.id, startedAt);

  const replyAgentId = await agent("Fix the parser", "Keep empty lines when parsing", "idle", {
    mockAssistantResponse: REPLY,
  });
  const toolsAgentId = await agent("Run commands", "Emit 3 tool agent stream updates", "idle");
  const failedAgentId = await agent("Failed turn", "Emit a synthetic turn failure", "error");
  const planAgentId = await agent("Plan approval", "Emit a synthetic plan approval", "permission");
  const questionAgentId = await agent("Questions", "Emit synthetic questions", "permission");

  const { terminal } = await client.createTerminal(world.repo, "Tests", undefined, {
    workspaceId: workspace.id,
  });
  if (!terminal) throw new Error("The terminal did not open");
  // Text sent before the prompt would be shown twice.
  const deadline = Date.now() + 10_000;
  while (!(await client.captureTerminal(terminal.id)).lines[0]?.startsWith("$")) {
    if (Date.now() > deadline) throw new Error("The shell never showed a prompt");
    await delay(20);
  }
  client.sendTerminalInput(terminal.id, {
    type: "input",
    data: "printf '\\033[32mpassed\\033[0m 12\\n\\033[31mfailed\\033[0m 1\\n'\r",
  });

  await writeFile(path.join(world.repo, "src", "main.txt"), "one\n2\nthree\nfour\n");
  await mkdir(path.join(world.repo, "docs"));
  await writeFile(path.join(world.repo, "docs", "notes.md"), "# Notes\n\nA new file.\n");
  return {
    startedAt,
    finishedAt: new Date().toISOString(),
    workspaceId: workspace.id,
    replyAgentId,
    toolsAgentId,
    failedAgentId,
    planAgentId,
    questionAgentId,
    terminalId: terminal.id,
  };
}
