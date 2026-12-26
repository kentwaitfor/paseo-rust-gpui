// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/tool-calls.e2e.test.ts. The prompts were changed to those
// that the scripted models understand, so the tests can name each row exactly. They also ask for the agent's events now,
// see agent-basics.e2e.test.ts.
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";
import { createMessageCollector } from "../../support/message-collector.ts";

let ctx: DaemonTestContext;
let file: string;

beforeEach(async () => {
  ctx = await createDaemonTestContext({ claude: true });
  file = path.join(ctx.daemon.workDir, "test.txt");
  writeFileSync(file, "hello world\n");
});

afterEach(() => ctx.cleanup(), 60_000);

/** The last state of each tool call that the client hears about. */
async function toolCalls(provider: string, modeId: string, prompt: string) {
  const { client, daemon } = ctx;
  const collector = createMessageCollector(client);
  const agent = await client.createAgent({ provider, cwd: daemon.workDir, modeId });
  await client.observeTimeline([agent.id]).ready;
  await client.sendMessage(agent.id, prompt);
  expect((await client.waitForFinish(agent.id, 30_000)).status).toBe("idle");
  const items = collector.messages.flatMap((message) => {
    if (message.type !== "agent_stream" || message.payload.agentId !== agent.id) return [];
    const { event } = message.payload;
    return event.type === "timeline" && event.item.type === "tool_call" ? [event.item] : [];
  });
  collector.unsubscribe();
  await client.deleteAgent(agent.id);
  return [...new Map(items.map((item) => [item.callId, item])).values()];
}

describe("tool call structure", { timeout: 60_000 }, () => {
  const claude = async (tool: string, input: object) => {
    const [read, ...others] = await toolCalls(
      "claude",
      "bypassPermissions",
      `TOOL ${tool} ${JSON.stringify(input)}`,
    );
    expect(others).toEqual([]);
    return read;
  };
  const codex = (prompt: string) => toolCalls("codex", "full-access", prompt);

  test("Claude agent: Read tool", async () => {
    const detail = { type: "read", filePath: file, content: expect.stringContaining("hello world") };
    expect(await claude("Read", { file_path: file })).toMatchObject({ name: "Read", status: "completed", detail });
  });

  test("Claude agent: Bash tool", async () => {
    const detail = { type: "shell", command: "echo hello", output: expect.stringContaining("hello") };
    const input = { command: "echo hello", description: "Say hello" };
    expect(await claude("Bash", input)).toMatchObject({ name: "Bash", status: "completed", detail });
  });

  test("Claude agent: Edit tool", async () => {
    const input = { file_path: file, old_string: "hello", new_string: "goodbye" };
    const call = await claude("Edit", input);
    // Claude Code refuses to change a file that it has not read.
    const detail = { type: "edit", filePath: file, oldString: "hello", newString: "goodbye" };
    expect(call).toMatchObject({ name: "Edit", detail });
  });

  test("Codex agent: shell command", async () => {
    const [call, ...others] = await codex("Run the command `echo hello`");
    expect(others).toEqual([]);
    const detail = { type: "shell", command: expect.stringContaining("echo hello") };
    expect(call).toMatchObject({ name: "shell", status: "completed", detail });
  });

  test("Codex agent: file read", async () => {
    const [call, ...others] = await codex(`Run the command \`cat ${file}\``);
    expect(others).toEqual([]);
    const output = expect.stringContaining("hello world");
    expect(call).toMatchObject({ name: "shell", status: "completed", detail: { type: "shell", output } });
  });

  test("Codex agent: file edit", async () => {
    const [call, ...others] = await codex(`EDIT ${file} | goodbye world`);
    expect(others).toEqual([]);
    const detail = { type: "edit", filePath: "test.txt", unifiedDiff: expect.stringContaining("+goodbye world") };
    expect(call).toMatchObject({ name: "apply_patch", status: "completed", detail });
    expect(readFileSync(file, "utf8")).toBe("goodbye world\n");
  });
});
