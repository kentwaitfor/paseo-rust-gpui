// After Paseo 0.22.4, packages/server/src/server/agent/providers/codex-app-server-agent.local.e2e.test.ts.
// What changed:
// - A client talks to the daemon. Paseo's tests call the provider and the agent manager. A reload is `refreshAgent`.
// - The instructions come from the daemon's own setting, and the daemon restarts between them. Paseo's test gives them
//   as those of a plugin. Codex gets both in the same way.
// - The real `codex` runs, with a scripted model. The tests are skipped if it is not installed.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import type { SessionOutboundMessage } from "@getpaseo/protocol/messages";
import { describe, expect, test } from "vitest";
import { TestDaemon } from "../../../support/daemon-program.ts";
import { DaemonClient } from "../../../support/daemon-client.ts";
import {
  createDaemonTestContext,
  type DaemonTestContext,
} from "../../../support/daemon-test-context.ts";
import { type ModelEvent, OwnModel, send } from "../../../support/own-model.ts";
import { readSavedAgent } from "../../../support/saved-state.ts";

type StreamMessage = Extract<SessionOutboundMessage, { type: "agent_stream" }>;
type TimelineItem = Extract<StreamMessage["payload"]["event"], { type: "timeline" }>["item"];

const codexTest = test.runIf(process.env.PARITY_CODEX);

function codexSettings(url: string, streamMaxRetries = 0): string {
  return `
model = "mock-model"
approval_policy = "on-request"
sandbox_mode = "read-only"

model_provider = "mock_provider"

[model_providers.mock_provider]
name = "Mock provider for test"
base_url = "${url}/v1"
wire_api = "responses"
request_max_retries = 0
stream_max_retries = ${streamMaxRetries}
`;
}

function created(id: string): ModelEvent {
  return { type: "response.created", response: { id } };
}

function finished(id: string): ModelEvent {
  const usage = {
    input_tokens: 0,
    input_tokens_details: null,
    output_tokens: 0,
    output_tokens_details: null,
    total_tokens: 0,
  };
  return { type: "response.completed", response: { id, usage } };
}

function says(text: string): ModelEvent[] {
  const message = {
    type: "message",
    role: "assistant",
    id: "msg-1",
    content: [{ type: "output_text", text }],
  };
  return [
    created("resp-2"),
    { type: "response.output_item.done", item: message },
    finished("resp-2"),
  ];
}

const QUESTION = {
  id: "confirm_path",
  header: "Confirm",
  question: "Proceed with the plan?",
  options: [
    { label: "Yes (Recommended)", description: "Continue the current plan." },
    { label: "No", description: "Stop and revisit the approach." },
  ],
};

function asks(callId: string): ModelEvent[] {
  const call = {
    type: "function_call",
    call_id: callId,
    name: "request_user_input",
    arguments: JSON.stringify({ questions: [QUESTION] }),
  };
  return [
    created("resp-1"),
    { type: "response.output_item.done", item: call },
    finished("resp-1"),
  ];
}

/** A model that gives these answers, and then says "done". */
function modelWith(...answers: ModelEvent[][]): Promise<OwnModel> {
  return OwnModel.start("/v1/responses", (response, index) =>
    send(response, answers[index] ?? says("done")),
  );
}

function newAgent(ctx: DaemonTestContext) {
  return ctx.client.createAgent({
    provider: "codex",
    cwd: ctx.daemon.workDir,
    modeId: "auto",
    model: "mock-model",
    title: "Local Codex",
  });
}

async function takeTurn(client: DaemonClient, agentId: string, prompt: string): Promise<void> {
  await client.sendMessage(agentId, prompt);
  expect(await client.waitForFinish(agentId, 20_000)).toMatchObject({ status: "idle", error: null });
}

async function threadOf(client: DaemonClient, agentId: string): Promise<string | undefined> {
  return (await client.fetchAgent(agentId))?.agent.persistence?.sessionId;
}

/** The entries for calls of one tool, as they arrive. */
function toolCalls(client: DaemonClient, agentId: string, name: string) {
  const calls: Extract<TimelineItem, { type: "tool_call" }>[] = [];
  client.subscribeAgentTimeline(agentId, (message) => {
    if (message.type !== "agent_stream") return;
    const { event } = message.payload;
    if (event.type === "timeline" && event.item.type === "tool_call" && event.item.name === name) {
      calls.push(event.item);
    }
  });
  return calls;
}

describe("Codex app-server provider (local e2e)", () => {
  codexTest(
    "delivers changed and removed instructions to the model across process restarts",
    async () => {
      const root = mkdtempSync(path.join(tmpdir(), "codex-snapshot-"));
      const model = await modelWith();
      /** Starts a daemon with these instructions, and does something with a client. */
      const withInstructions = async <T>(
        appendSystemPrompt: string,
        use: (ctx: DaemonTestContext) => Promise<T>,
      ): Promise<T> => {
        const ctx = await createDaemonTestContext({
          codexSettings: codexSettings(model.url),
          paseoHomeRoot: path.join(root, "home"),
          workDir: path.join(root, "work"),
          config: { daemon: { appendSystemPrompt } },
        });
        try {
          return await use(ctx);
        } finally {
          await ctx.cleanup();
        }
      };
      const snapshots = () => model.requests.at(-1)?.match(/paseo_instruction_snapshot/g);
      try {
        const agentId = await withInstructions("old snapshot", async (ctx) => {
          const agent = await newAgent(ctx);
          await takeTurn(ctx.client, agent.id, "continue");
          return agent.id;
        });
        const goOn = (ctx: DaemonTestContext) => takeTurn(ctx.client, agentId, "continue");
        expect(model.requests.at(-1)).toContain("old snapshot");
        expect(model.requests.at(-1)).not.toContain("paseo_instruction_snapshot");
        await withInstructions("new snapshot", goOn);
        expect(model.requests.at(-1)).toContain("new snapshot");
        expect(snapshots()).toHaveLength(2);
        await withInstructions("new snapshot", goOn);
        expect(snapshots()).toHaveLength(2);
        await withInstructions("", goOn);
        expect(model.requests.at(-1)).toContain('\\"instructions\\":\\"\\"');
        expect(snapshots()).toHaveLength(4);
      } finally {
        await model.stop();
        rmSync(root, { recursive: true, force: true });
      }
    },
    60_000,
  );

  codexTest(
    "concurrent import scans initialize successfully in a fresh shared Codex home",
    async () => {
      for (let round = 0; round < 4; round++) {
        const daemon = await TestDaemon.start({ codexSettings: "" });
        const client = new DaemonClient({ url: daemon.url });
        try {
          await client.connect();
          const results = await Promise.all(
            Array.from({ length: 24 }, () =>
              client.fetchRecentProviderSessions({ providers: ["codex"], limit: 1 }),
            ),
          );
          for (const { entries, providerErrors } of results) {
            expect({ entries, errors: providerErrors ?? [] }).toEqual({ entries: [], errors: [] });
          }
        } finally {
          await client.close();
          await daemon.close();
        }
      }
    },
    60_000,
  );

  codexTest(
    "reloads a persisted idle thread repeatedly without overlapping writers",
    async () => {
      const model = await modelWith(says("saved"));
      const ctx = await createDaemonTestContext({ codexSettings: codexSettings(model.url) });
      try {
        const { id } = await newAgent(ctx);
        await takeTurn(ctx.client, id, "save this turn");
        const threadId = await threadOf(ctx.client, id);
        expect(threadId).toBeTruthy();
        for (let i = 0; i < 3; i++) {
          await ctx.client.refreshAgent(id);
          const reloaded = await ctx.client.fetchAgent(id);
          expect(reloaded?.agent.persistence?.sessionId).toBe(threadId);
          expect(reloaded?.agent.status).toBe("idle");
        }
        await takeTurn(ctx.client, id, "continue after reload");
      } finally {
        await ctx.cleanup();
        await model.stop();
      }
    },
    30_000,
  );

  codexTest(
    "reopens a promptless agent repeatedly before its first model request",
    async () => {
      const ctx = await createDaemonTestContext({ codexSettings: "" });
      try {
        const { id } = await newAgent(ctx);
        // A real app-server rejects an unsaved thread on resume. No model request is
        // needed to prove that reopening the agent remains safe before its first turn.
        for (let i = 0; i < 2; i++) {
          await ctx.client.refreshAgent(id);
          const reopened = await ctx.client.fetchAgent(id);
          expect(reopened?.agent.status).toBe("idle");
          expect(reopened?.agent.persistence).toBeNull();
        }
        expect(readSavedAgent(ctx.daemon.paseoHome, id)?.persistence).toBeNull();
      } finally {
        await ctx.cleanup();
      }
    },
    30_000,
  );

  codexTest(
    "reopens an agent that was never prompted without resuming its unsaved thread",
    async () => {
      const model = await modelWith(says("first"), says("second"));
      const ctx = await createDaemonTestContext({ codexSettings: codexSettings(model.url) });
      const saved = (id: string) => readSavedAgent(ctx.daemon.paseoHome, id)?.persistence;
      try {
        const { id, persistence } = await newAgent(ctx);
        // Codex writes a thread's rollout at its first turn, so there is nothing to resume yet.
        expect(persistence).toBeNull();
        expect(saved(id)).toBeNull();

        await ctx.client.refreshAgent(id);
        await takeTurn(ctx.client, id, "first prompt after reopening");
        const threadId = await threadOf(ctx.client, id);
        expect(threadId).toEqual(expect.any(String));
        await expect.poll(() => saved(id)?.sessionId).toBe(threadId);

        await ctx.client.refreshAgent(id);
        expect(await threadOf(ctx.client, id)).toBe(threadId);
        await takeTurn(ctx.client, id, "continue the saved thread");
        expect(model.requests.at(-1)).toContain("first prompt after reopening");
      } finally {
        await ctx.cleanup();
        await model.stop();
      }
    },
    30_000,
  );

  codexTest(
    "surfaces request_user_input from the app-server as question permissions and timeline tool calls",
    async () => {
      const model = await modelWith(asks("call1"), says("done"));
      const ctx = await createDaemonTestContext({ codexSettings: codexSettings(model.url) });
      const { client } = ctx;
      try {
        const agent = await client.createAgent({
          provider: "codex",
          cwd: ctx.daemon.workDir,
          modeId: "auto",
          model: "mock-model",
          thinkingOptionId: "medium",
          title: "Local Codex",
        });
        await client.applyAgentConfig(agent.id, { options: { plan_mode: true } });
        const calls = toolCalls(client, agent.id, "request_user_input");

        await client.sendMessage(agent.id, "ask something");
        const asking = await client.waitForFinish(agent.id, 15_000);
        expect(asking.status).toBe("permission");
        const [request] = asking.final?.pendingPermissions ?? [];
        expect(request).toMatchObject({
          provider: "codex",
          kind: "question",
          name: "request_user_input",
        });
        expect(request?.input).toEqual({ questions: [{ ...QUESTION, isOther: true }] });
        await expect.poll(() => calls.map(({ status }) => status)).toContain("running");

        await client.respondToPermission(agent.id, request!.id, {
          behavior: "allow",
          updatedInput: { answers: { Confirm: "Yes (Recommended)" } },
        });

        expect(await client.waitForFinish(agent.id, 15_000)).toMatchObject({
          status: "idle",
          error: null,
        });
        await expect.poll(() => calls.map(({ status }) => status)).toContain("completed");
        const completed = calls.find(({ status }) => status === "completed");
        expect(completed?.metadata).toMatchObject({
          answers: { confirm_path: ["Yes (Recommended)"] },
        });
        expect(
          model.requests.some(
            (body) =>
              body.includes('"type":"function_call_output"') && body.includes('"call_id":"call1"'),
          ),
        ).toBe(true);

        const { entries } = await client.fetchAgentTimeline(agent.id, {});
        const [answer] = entries.flatMap(({ item }) =>
          item.type === "assistant_message" ? [item] : [],
        ).slice(-1);
        expect(answer?.text.trim()).toBe("done");
      } finally {
        await ctx.cleanup();
        await model.stop();
      }
    },
    30_000,
  );

  codexTest(
    "shows Codex reconnecting a dropped model stream until the reply arrives",
    async () => {
      // A stream that ends before `response.completed` makes Codex reconnect.
      const dropped = [created("resp-dropped")];
      const model = await modelWith(dropped, dropped, says("recovered"));
      const ctx = await createDaemonTestContext({ codexSettings: codexSettings(model.url, 2) });
      try {
        const { id } = await newAgent(ctx);
        const retries = toolCalls(ctx.client, id, "codex_retry");

        await takeTurn(ctx.client, id, "reply after reconnecting");
        const seen = () =>
          retries.map(
            ({ status, detail }) =>
              `${status}: ${detail.type === "plain_text" ? detail.label : ""}`,
          );
        await expect
          .poll(seen)
          .toEqual([
            "running: Reconnecting... 1/2",
            "running: Reconnecting... 2/2",
            "completed: Reconnected",
          ]);
        expect(new Set(retries.map(({ callId }) => callId)).size).toBe(1);
        expect(model.requests).toHaveLength(3);
      } finally {
        await ctx.cleanup();
        await model.stop();
      }
    },
    30_000,
  );
});
