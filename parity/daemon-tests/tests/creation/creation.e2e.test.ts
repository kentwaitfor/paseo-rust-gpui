// After Paseo 0.22.4, packages/server/src/server/creation/creation.e2e.test.ts. The stand-in for Codex holds, fails and
// counts what Paseo's fake provider does inside the daemon. These things are left out, because they cannot be seen or
// caused from outside: the events of an agent's first turn while it is being created, the model that names a workspace,
// and a provider without support for a launch wrap. All built-in providers have it. The tests with a tool policy use Codex,
// because there is no stand-in for Pi. The tests marked (phase 3) need Git worktrees.
import { execFileSync } from "node:child_process";
import type { z } from "zod";
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { BUILTIN_PROVIDER_IDS } from "@getpaseo/protocol/provider-manifest";
import { WebSocket } from "ws";
import { SessionInboundMessageSchema, WSOutboundMessageSchema } from "@getpaseo/protocol/messages";
import { randomUUID } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile, readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { expect, test } from "vitest";
import photon from "@silvia-odwyer/photon-node";
import type { AgentSnapshotPayload, CreationSnapshot, SessionOutboundMessage } from "@getpaseo/protocol/messages";
import type { CodexStandIn } from "../../support/codex-stand-in.ts";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon, type TestDaemonOptions } from "../../support/daemon-program.ts";

const START = "thread/start";

function createCreationDaemon(options: TestDaemonOptions = {}): Promise<TestDaemon> {
  return TestDaemon.start({
    ...options,
    // Installed provider CLIs must not change when background naming starts.
    providerOverrides: Object.fromEntries(
      BUILTIN_PROVIDER_IDS.map((id) => [id, { enabled: id === "codex" }]),
    ),
  });
}

interface PromptBlock {
  type: string;
  text?: string;
  path?: string;
}

/** What Codex got as prompts, without those of the daemon itself, which names things in the background. */
function promptsTo(codex: CodexStandIn, firstPrompt: string): PromptBlock[][] {
  const turns = codex
    .requests("turn/start")
    .map(({ params }) => ({ thread: params.threadId, input: params.input as PromptBlock[] }));
  const thread = turns.find(({ input }) => input[0]?.text === firstPrompt)?.thread;
  return turns.filter((turn) => thread !== undefined && turn.thread === thread).map(({ input }) => input);
}

/** The conversations of agents. The daemon's own ones are not kept. */
function agentStarts(codex: CodexStandIn): unknown[] {
  return codex.requests(START).filter(({ params }) => !params.ephemeral);
}

async function readPng(input: PromptBlock[]): Promise<{ width: number; height: number }> {
  const image = input.find(({ type }) => type === "localImage");
  if (!image?.path) throw new Error(`Expected an image in ${JSON.stringify(input).slice(0, 300)}`);
  const bytes = await readFile(image.path);
  expect(bytes.subarray(1, 4).toString("ascii")).toBe("PNG");
  return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
}

test("creation progresses before agent readiness and continues after the disconnected Session is cleaned up", async () => {
  const ready = Promise.withResolvers<CreationSnapshot>();
  const directory = await mkdtemp(join(tmpdir(), "creation-wire-"));
  const daemon = await createCreationDaemon();
  const { codex } = daemon;
  codex.hold(START);
  const client = new DaemonClient({
    url: daemon.url,
    appVersion: "0.7.2",
    clientId: "creation-subscriber",
  });
  const observer = new DaemonClient({
    url: daemon.url,
    appVersion: "0.7.2",
    clientId: "creation-independent-observer",
  });
  const observerMessages: SessionOutboundMessage[] = [];
  const unsubscribe = observer.subscribeRawMessages((message) => observerMessages.push(message));
  const workspaceId = "wks_0123456789abcdef";
  const agentId = randomUUID();
  const request = {
    idempotencyKey: "workspace-one",
    workspaceId,
    source: { kind: "directory" as const, path: directory },
    agent: {
      agentId,
      provider: "codex",
      cwd: directory,
      initialPrompt: "Create once",
      clientMessageId: "initial-one",
    },
  };
  try {
    await client.connect();
    await observer.connect();
    const first = client.createWorkspace({
      ...request,
      onEvent: (snapshot) => {
        if (snapshot.phase === "workspace_ready") ready.resolve(snapshot);
      },
    });
    void first.catch(() => undefined);
    const snapshot = await ready.promise;
    expect(snapshot).toMatchObject({ workspaceId, agentId, phase: "workspace_ready" });
    expect((await observer.fetchAgents()).entries).toHaveLength(0);
    expect(
      observerMessages.filter((message) => message.type === "workspace.create.update"),
    ).toHaveLength(0);
    await client.close();
    // The daemon forgets a session 90 s after its client has gone.
    await delay(95_000);
    await expect(first).rejects.toThrow("closed");
    // A disconnected form cannot prevent the provider or initial prompt from starting.
    codex.release(START);
    await expect.poll(() => promptsTo(codex, "Create once"), { timeout: 10_000 }).toHaveLength(1);
    const replay = await observer.createWorkspace(request);
    expect(replay.error).toBeNull();
    expect(replay.workspace?.id).toBe(workspaceId);
    expect(replay.agent?.id).toBe(agentId);
    expect(replay.agent?.title).toBe("Create once");
    expect(agentStarts(codex)).toHaveLength(1);
    expect(promptsTo(codex, "Create once")).toHaveLength(1);
    const conflict = await observer.createWorkspace({
      ...request,
      idempotencyKey: "another-intent",
    });
    expect(conflict.error).toBe("workspace_id_conflict");
    expect(agentStarts(codex)).toHaveLength(1);
  } finally {
    codex.release(START);
    unsubscribe();
    await client.close();
    await observer.close();
    await daemon.close();
    await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
  }
}, 150_000);

async function connectCreationPeer(port: number) {
  const timeout = 30_000;
  const socket = new WebSocket(`ws://127.0.0.1:${port}/ws`);
  const frames: SessionOutboundMessage[] = [];
  socket.on("message", (data) => {
    const frame = WSOutboundMessageSchema.parse(JSON.parse(data.toString()));
    if (frame.type === "session") frames.push(frame.message);
  });
  await new Promise<void>((resolve, reject) => {
    socket.once("open", resolve);
    socket.once("error", reject);
  });
  socket.send(
    JSON.stringify({
      type: "hello",
      clientType: "browser",
      clientId: randomUUID(),
      protocolVersion: 1,
      appVersion: "0.8.0",
    }),
  );
  await expect
    .poll(() => frames.some((m) => m.type === "status" && m.payload.status === "server_info"), {
      timeout,
    })
    .toBe(true);
  return {
    close: () => socket.close(),
    request: async (
      message: z.input<typeof SessionInboundMessageSchema> & { requestId: string },
    ) => {
      socket.send(JSON.stringify({ type: "session", message }));
      const response = () =>
        frames.find(
          (m) =>
            "payload" in m && "requestId" in m.payload && m.payload.requestId === message.requestId,
        );
      await expect.poll(response, { timeout }).toBeDefined();
      return response()!;
    },
  };
}

test.each([false, true])(
  "workspace identity does not depend on subscribing (first subscribe=%s)",
  async (subscribe) => {
    const directory = await mkdtemp(join(tmpdir(), "creation-identity-"));
    const daemon = await createCreationDaemon();
    const peer = await connectCreationPeer(daemon.port);
    try {
      const request = {
        type: "workspace.create.request" as const,
        source: { kind: "directory" as const, path: directory },
        idempotencyKey: "same-workspace",
      };
      const first = await peer.request({ ...request, requestId: "first", subscribe });
      const replay = await peer.request({ ...request, requestId: "replay", subscribe: !subscribe });
      if (first.type !== "workspace.create.response" || replay.type !== "workspace.create.response")
        throw new Error("Expected workspace responses");
      expect(first.payload.error).toBeNull();
      expect(replay.payload.error).toBeNull();
      expect(replay.payload.workspace?.id).toBe(first.payload.workspace?.id);
    } finally {
      peer.close();
      await daemon.close();
      await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  60000,
);

test.each(["create_agent_request", "agent.create.request"] as const)(
  "legacy and modern agent RPCs share one creation identity (first %s)",
  async (type) => {
    const directory = await mkdtemp(join(tmpdir(), "creation-agent-identity-"));
    const daemon = await createCreationDaemon();
    const { codex } = daemon;
    codex.hold(START);
    const peer = await connectCreationPeer(daemon.port);
    try {
      const request = {
        config: { provider: "codex", cwd: directory },
        idempotencyKey: "same-agent",
      };
      const pending = peer.request({ ...request, type, requestId: "first" });
      await codex.arrived(START);
      // A real provider or Git checkout may take longer than Vitest's default 1s poll budget.
      await delay(1_200);
      codex.release(START);
      const first = await pending;
      const replay = await peer.request({
        ...request,
        type: type === "agent.create.request" ? "create_agent_request" : "agent.create.request",
        requestId: "replay",
      });
      const createdAgent = (message: SessionOutboundMessage) => {
        if (message.type === "agent.create.response") {
          expect(message.payload.error).toBeNull();
          return message.payload.agent;
        }
        if (message.type === "status" && message.payload.status === "agent_created")
          return message.payload.agent as AgentSnapshotPayload;
        throw new Error(`Unexpected creation result ${JSON.stringify(message)}`);
      };
      expect(createdAgent(replay)?.id).toBe(createdAgent(first)?.id);
      const agentId = createdAgent(first)!.id;
      const editor = new DaemonClient({ url: daemon.url });
      await editor.connect();
      await editor.updateAgent(agentId, { name: "Updated after creation" });
      await editor.close();
      const legacyReplay = await peer.request({
        ...request,
        type: "create_agent_request",
        requestId: "legacy-after-update",
      });
      expect(createdAgent(legacyReplay)?.title).toBe("Updated after creation");
      expect(agentStarts(codex)).toHaveLength(1);
    } finally {
      peer.close();
      await daemon.close();
      await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  60000,
);

test("legacy keyed creation preserves checkout error codes (phase 3)", async () => {
  const directory = await mkdtemp(join(tmpdir(), "creation-checkout-error-"));
  execFileSync("git", ["init", "-b", "main", directory], { stdio: "pipe" });
  execFileSync(
    "git",
    [
      "-c",
      "user.name=Test",
      "-c",
      "user.email=test@example.com",
      "commit",
      "--allow-empty",
      "-m",
      "initial",
    ],
    { cwd: directory, stdio: "pipe" },
  );
  const daemon = await createCreationDaemon();
  const peer = await connectCreationPeer(daemon.port);
  try {
    const result = await peer.request({
      type: "create_agent_request",
      requestId: "missing-branch",
      idempotencyKey: "missing-branch",
      config: { provider: "codex", cwd: directory },
      worktree: { mode: "checkout-branch", branch: "does-not-exist" },
    });
    expect(result).toMatchObject({
      type: "status",
      payload: { status: "agent_create_failed", errorCode: "unknown_branch" },
    });
  } finally {
    peer.close();
    await daemon.close();
    await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
  }
}, 60000);

test.each(["agent", "workspace"] as const)(
  "%s creation succeeds when the provider rejects its initial prompt",
  async (kind) => {
    const directory = await mkdtemp(join(tmpdir(), "creation-prompt-rejected-"));
    const rejection = "Input exceeds the maximum length of 1048576 characters.";
    const daemon = await createCreationDaemon();
    const { codex } = daemon;
    codex.failOnce("turn/start", rejection, '"text":"Continue the attached conversation."');
    const client = new DaemonClient({
      url: daemon.url,
      appVersion: "0.11.1",
    });
    const snapshots: CreationSnapshot[] = [];
    const agent = {
      config: { provider: "codex", cwd: directory },
      initialPrompt: "Continue the attached conversation.",
      clientMessageId: "draft:initial-message",
    };
    try {
      await client.connect();
      const submit = async () => {
        const common = {
          idempotencyKey: "rejected-first-prompt",
          onEvent: (snapshot: CreationSnapshot) => snapshots.push(snapshot),
        };
        if (kind === "agent") return client.createAgent({ ...common, ...agent });
        const result = await client.createWorkspace({
          ...common,
          source: { kind: "directory", path: directory },
          agent,
        });
        expect(result.error).toBeNull();
        return result.agent!;
      };
      const created = await submit();
      expect(created).toMatchObject({ status: "error", lastError: rejection });
      expect(snapshots.map((snapshot) => snapshot.phase)).not.toContain("prompt_started");
      expect(snapshots.at(-1)).toMatchObject({
        phase: "completed",
        error: null,
        agent: { id: created.id },
      });
      const expectedTimeline = [
        {
          type: "user_message",
          text: agent.initialPrompt,
          clientMessageId: agent.clientMessageId,
          messageId: agent.clientMessageId,
        },
        { type: "assistant_message", text: `[System Error] ${rejection}` },
      ];
      expect(
        (await client.fetchAgentTimeline(created.id)).entries.map((entry) => entry.item),
      ).toEqual(expectedTimeline);
      expect((await submit()).id).toBe(created.id);
      expect(
        (await client.fetchAgentTimeline(created.id)).entries.map((entry) => entry.item),
      ).toEqual(expectedTimeline);
      expect((await client.fetchAgents()).entries).toHaveLength(1);
      expect(agentStarts(codex)).toHaveLength(1);
      expect(promptsTo(codex, agent.initialPrompt)).toHaveLength(1);
    } finally {
      await client.close();
      await daemon.close();
      await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  60000,
);

test("combined worktree and agent creation owns setup on the workspace and replays one identity (phase 3)", async () => {
  const directory = await mkdtemp(join(tmpdir(), "workspace-owned-setup-"));
  const daemon = await createCreationDaemon();
  const client = new DaemonClient({ url: daemon.url });
  try {
    await initializeSetupRepository(directory);
    await client.connect();
    const input = {
      idempotencyKey: "combined-workspace-setup",
      source: { kind: "worktree" as const, cwd: directory, worktreeSlug: "combined-setup" },
      agent: { config: { provider: "codex", cwd: directory } },
    };
    const first = await client.createWorkspace(input);
    const replay = await client.createWorkspace(input);
    expect(first.error).toBeNull();
    expect(replay.error).toBeNull();
    expect(replay.workspace?.id).toBe(first.workspace?.id);
    expect(replay.agent?.id).toBe(first.agent?.id);
    if (!first.workspace || !first.agent) throw new Error("Expected combined creation resources");
    const observation = client.observeWorkspaceSetup(first.workspace.id);
    await observation.ready;
    await expect
      .poll(async () => (await client.fetchWorkspaceSetupStatus(first.workspace!.id)).snapshot, {
        timeout: 10000,
      })
      .toMatchObject({
        status: "completed",
        detail: {
          log: "",
          commands: [
            expect.objectContaining({
              log: expect.stringContaining("workspace setup output\n"),
              status: "completed",
            }),
          ],
        },
      });
    await observation.release();
    expect(await readFile(join(first.workspace.workspaceDirectory!, "setup-runs"), "utf8")).toBe(
      "once\n",
    );
    const timeline = await client.fetchAgentTimeline(first.agent.id);
    expect(
      timeline.entries.map((entry) => entry.item).filter((item) => item.type === "tool_call"),
    ).toEqual([]);
    expect(first.agent.workspaceId).toBe(first.workspace.id);
    const conflict = await client.createWorkspace({
      ...input,
      source: { ...input.source, worktreeSlug: "different-intent" },
    });
    expect(conflict.error).toBe("workspace_request_key_conflict");
  } finally {
    await client.close();
    await daemon.close();
    await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
  }
}, 60000);

test.each(["create_agent_request", "agent.create.request"] as const)(
  "%s rejects agent worktree placement at the wire boundary",
  async (type) => {
    const directory = await mkdtemp(join(tmpdir(), "agent-worktree-rejected-"));
    const daemon = await createCreationDaemon();
    const peer = await connectCreationPeer(daemon.port);
    try {
      for (const placement of [{ git: { createWorktree: true } }, { worktreeName: "legacy" }]) {
        const response = await peer.request({
          type,
          requestId: randomUUID(),
          config: { provider: "codex", cwd: directory },
          ...placement,
        });
        if (response.type !== "agent.create.response" && response.type !== "status")
          throw new Error("Expected agent creation response");
        const error = response.payload.error;
        expect(error).toContain("createWorkspace");
      }
    } finally {
      peer.close();
      await daemon.close();
      await rm(directory, { recursive: true, force: true });
    }
  },
);

test.each([
  ["workspace.create", "directory", "manual"],
  ["workspace.create", "directory", "automatic"],
  ["workspace.create", "managed_directory", "automatic"],
  ["agent.create", "directory", "manual"],
  ["agent.create", "directory", "automatic"],
] as const)(
  "%s (%s) names a workspace from an inline screenshot with %s metadata generation",
  async (route, sourceKind, mode) => {
    const root = await mkdtemp(join(tmpdir(), "creation-image-title-"));
    const cwd = join(root, "project");
    await mkdir(cwd);
    try {
      const daemon = await createCreationDaemon({
        paseoHomeRoot: root,
        workDir: cwd,
      });
      const client = new DaemonClient({
        url: daemon.url,
        ...(sourceKind === "managed_directory"
          ? { capabilities: { [CLIENT_CAPS.projectlessWorkspaces]: true } }
          : {}),
      });
      try {
        await client.connect();
        if (mode === "manual") {
          await client.patchDaemonConfig({
            metadataGeneration: { providers: [{ provider: "mock", model: "ten-second-stream" }] },
          });
        }
        const agent = {
          provider: "mock",
          cwd: sourceKind === "managed_directory" ? "" : cwd,
          model: "ten-second-stream",
          initialPrompt: "",
          images: [
            {
              mimeType: "image/png",
              data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==",
            },
          ],
        };
        const workspaceId =
          route === "workspace.create"
            ? (
                await client.createWorkspace({
                  source:
                    sourceKind === "managed_directory"
                      ? { kind: "managed_directory" }
                      : { kind: "directory", path: cwd },
                  agent,
                })
              ).workspace?.id
            : (await client.createAgent(agent)).workspaceId;
        expect(workspaceId).toBeTruthy();
        await expect
          .poll(
            async () => {
              const { entries } = await client.fetchWorkspaces();
              return entries.find((workspace) => workspace.id === workspaceId)?.title;
            },
            { timeout: 5000 },
          )
          .toBe("1 image attachment");
      } finally {
        await client.close();
        await daemon.close();
      }
    } finally {
      await rm(root, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  20_000,
);

test.each([
  ["workspace.create", "directory", ""],
  ["workspace.create", "worktree", " (phase 3)"],
  ["agent.create", "worktree", " (phase 3)"],
] as const)(
  "automatic workspace naming uses the draft model before any agent has focus (%s, %s)%s",
  async (route, kind, _later) => {
    const root = await mkdtemp(join(tmpdir(), "creation-auto-name-draft-"));
    const cwd = join(root, "project");
    await mkdir(cwd);
    if (kind === "worktree") await initializeSetupRepository(cwd);
    try {
      const daemon = await createCreationDaemon({
        paseoHomeRoot: root,
        workDir: cwd,
      });
      const client = new DaemonClient({ url: daemon.url });
      try {
        await client.connect();
        const draft = {
          provider: "mock",
          cwd,
          model: "ten-second-stream",
          initialPrompt: '"Plan a library visit"',
        };
        const workspaceId =
          route === "agent.create"
            ? (
                await client.createAgent({
                  ...draft,
                  worktree: { mode: "branch-off", newBranch: "auto-name-draft" },
                })
              ).workspaceId
            : (
                await client.createWorkspace({
                  source: kind === "worktree" ? { kind, cwd } : { kind, path: cwd },
                  agent: draft,
                })
              ).workspace?.id;
        expect(workspaceId).toBeTruthy();
        await expect
          .poll(
            async () => {
              const { entries } = await client.fetchWorkspaces();
              return entries.find((workspace) => workspace.id === workspaceId)?.title;
            },
            { timeout: 5000 },
          )
          .toBe("Plan a library visit");
      } finally {
        await client.close();
        await daemon.close();
      }
    } finally {
      await rm(root, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  20_000,
);

test("creation clamps image attachments before provider dispatch and later turns stay usable", async () => {
  const directory = await mkdtemp(join(tmpdir(), "creation-image-clamp-"));
  const daemon = await createCreationDaemon();
  const sent = () => promptsTo(daemon.codex, "Describe this screenshot.");
  const client = new DaemonClient({ url: daemon.url });
  const raster = new photon.PhotonImage(new Uint8Array(4864 * 2524 * 4).fill(0x80), 4864, 2524);
  let data: string;
  try {
    data = Buffer.from(raster.get_bytes()).toString("base64");
  } finally {
    raster.free();
  }
  try {
    await client.connect();
    const agent = await client.createAgent({
      provider: "codex",
      cwd: directory,
      initialPrompt: "Describe this screenshot.",
      images: [{ data, mimeType: "image/png" }],
    });
    await client.waitForFinish(agent.id, 10_000);
    expect(await readPng(sent()[0])).toEqual({ width: 2000, height: 1038 });

    const clamped = await readFile(sent()[0].find(({ type }) => type === "localImage")!.path!, "base64");
    await client.sendMessage(agent.id, "Describe twenty more images.", {
      images: Array.from({ length: 20 }, () => ({ data: clamped, mimeType: "image/png" })),
    });
    await client.waitForFinish(agent.id, 10_000);
    await client.sendMessage(agent.id, "Continue without images.");
    await client.waitForFinish(agent.id, 10_000);
    expect(sent()).toHaveLength(3);
    expect(sent()[2].map(({ text }) => text)).toEqual(["Continue without images."]);

    const oversizedGif = Buffer.alloc(13);
    oversizedGif.write("GIF89a", 0, "ascii");
    oversizedGif.writeUInt16LE(4864, 6);
    oversizedGif.writeUInt16LE(2524, 8);
    await expect(
      client.sendMessage(agent.id, "Reject an oversized animation.", {
        images: [{ data: oversizedGif.toString("base64"), mimeType: "image/gif" }],
      }),
    ).rejects.toThrow("cannot be resized");
    await client.sendMessage(agent.id, "Continue after rejection.");
    await client.waitForFinish(agent.id, 10_000);
    expect(sent()).toHaveLength(4);
    expect(sent()[3].map(({ text }) => text)).toEqual(["Continue after rejection."]);

    const upload = await client.uploadFile({
      fileName: "retina.png",
      mimeType: "image/png",
      bytes: Buffer.from(data, "base64"),
    });
    expect(upload.error).toBeNull();
    expect(upload.file).toBeDefined();
    await client.sendMessage(agent.id, "Describe this uploaded screenshot.", {
      attachments: [{ ...upload.file!, role: "image" }],
    });
    await client.waitForFinish(agent.id, 10_000);
    expect(await readPng(sent()[4])).toEqual({ width: 2000, height: 1038 });

    await client.sendMessage(agent.id, "Continue after uploaded image.");
    await client.waitForFinish(agent.id, 10_000);
    expect(sent()).toHaveLength(6);
    expect(sent()[5].map(({ text }) => text)).toEqual(["Continue after uploaded image."]);
  } finally {
    await client.close();
    await daemon.close();
    await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
  }
}, 60000);

test.each([
  ["create_agent_request", " (phase 3)"],
  ["agent.create.request", " (phase 3)"],
  ["directory", " (phase 3)"],
  ["worktree", " (phase 3)"],
] as const)(
  "%s creation rejects oversized image attachments before provisioning resources%s",
  async (kind, _later) => {
    const directory = await mkdtemp(join(tmpdir(), "creation-image-limit-"));
    const daemon = await createCreationDaemon();
    const client = new DaemonClient({ url: daemon.url });
    const peer = await connectCreationPeer(daemon.port);
    const header = Buffer.alloc(24);
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]).copy(header);
    header.writeUInt32BE(13, 8);
    header.write("IHDR", 12, "ascii");
    header.writeUInt32BE(60_000, 16);
    header.writeUInt32BE(60_000, 20);
    const agent = {
      config: { provider: "codex", cwd: directory },
      initialPrompt: "Describe this image.",
      images: [{ data: header.toString("base64"), mimeType: "image/png" }],
    };
    try {
      await initializeSetupRepository(directory);
      await client.connect();
      const response =
        kind === "directory" || kind === "worktree"
          ? await peer.request({
              type: "workspace.create.request",
              requestId: "rejected-image",
              source:
                kind === "directory"
                  ? { kind: "directory", path: directory }
                  : { kind: "worktree", cwd: directory, worktreeSlug: "rejected-image" },
              agent,
            })
          : await peer.request({ ...agent, type: kind, requestId: "rejected-image" });
      expect(response).toMatchObject({
        payload: { error: expect.stringContaining("pixel decode ceiling") },
      });
      expect((await client.fetchAgents()).entries).toEqual([]);
      expect((await client.fetchWorkspaces()).entries).toEqual([]);
      expect((await client.getPaseoWorktreeList({ cwd: directory })).worktrees).toEqual([]);
    } finally {
      peer.close();
      await client.close();
      await daemon.close();
      await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  60000,
);

async function initializeSetupRepository(directory: string): Promise<void> {
  execFileSync("git", ["init", "-b", "main", directory], { stdio: "pipe" });
  await writeFile(
    join(directory, "paseo.json"),
    JSON.stringify({
      worktree: {
        setup: [
          "node -e \"require('fs').appendFileSync('setup-runs', 'once\\n'); console.log('workspace setup output')\"",
        ],
      },
    }),
  );
  execFileSync("git", ["add", "paseo.json"], { cwd: directory });
  execFileSync(
    "git",
    [
      "-c",
      "user.name=Test",
      "-c",
      "user.email=test@example.com",
      "-c",
      "commit.gpgsign=false",
      "commit",
      "-m",
      "setup fixture",
    ],
    { cwd: directory, stdio: "pipe" },
  );
}

test("Hub-shaped keyed agent worktree creation uses workspace setup and preserves resource identity (phase 3)", async () => {
  const directory = await mkdtemp(join(tmpdir(), "keyed-agent-workspace-setup-"));
  const daemon = await createCreationDaemon();
  const client = new DaemonClient({ url: daemon.url });
  const peer = await connectCreationPeer(daemon.port);
  try {
    await initializeSetupRepository(directory);
    await client.connect();
    const input = {
      type: "create_agent_request" as const,
      idempotencyKey: "keyed-agent-worktree",
      config: { provider: "codex", cwd: directory },
      worktree: { mode: "branch-off" as const, newBranch: "keyed-agent-setup", base: "main" },
    };
    const first = await peer.request({ ...input, requestId: "first" });
    const replay = await peer.request({ ...input, requestId: "replay" });
    if (
      first.type !== "status" ||
      first.payload.status !== "agent_created" ||
      replay.type !== "status" ||
      replay.payload.status !== "agent_created"
    )
      throw new Error("Expected agent creation responses");
    const agent = first.payload.agent as AgentSnapshotPayload;
    const replayed = replay.payload.agent as AgentSnapshotPayload;
    expect(replayed.id).toBe(agent.id);
    expect(replayed.workspaceId).toBe(agent.workspaceId);
    if (!agent.workspaceId) throw new Error("Expected agent workspace ownership");
    await expect
      .poll(async () => (await client.fetchWorkspaceSetupStatus(agent.workspaceId!)).snapshot, {
        timeout: 10000,
      })
      .toMatchObject({
        status: "completed",
        detail: {
          log: "",
          commands: [
            expect.objectContaining({ log: expect.stringContaining("workspace setup output\n") }),
          ],
        },
      });
    expect(await readFile(join(agent.cwd, "setup-runs"), "utf8")).toBe("once\n");
    expect(
      (await client.fetchAgentTimeline(agent.id)).entries
        .map((entry) => entry.item)
        .filter((item) => item.type === "tool_call"),
    ).toEqual([]);
    const conflict = await peer.request({
      ...input,
      requestId: "conflict",
      worktree: { ...input.worktree, newBranch: "different-intent" },
    });
    expect(conflict).toMatchObject({
      type: "status",
      payload: { status: "agent_create_failed", error: "agent_request_key_conflict" },
    });
  } finally {
    peer.close();
    await client.close();
    await daemon.close();
    await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
  }
}, 60000);

type AgentCreationRpc = "create_agent_request" | "agent.create.request";

const agentCreationRpcs = [
  { type: "create_agent_request", idempotencyKey: undefined },
  { type: "create_agent_request", idempotencyKey: "keyed" },
  { type: "agent.create.request", idempotencyKey: "keyed" },
] as const satisfies ReadonlyArray<{ type: AgentCreationRpc; idempotencyKey?: string }>;

function createdAgentProvider(message: SessionOutboundMessage): string {
  if (message.type === "status" && message.payload.status === "agent_created")
    return (message.payload.agent as AgentSnapshotPayload).provider;
  if (message.type === "agent.create.response" && message.payload.creation?.agent)
    return message.payload.creation.agent.provider;
  throw new Error(`Expected a created agent, got ${JSON.stringify(message)}`);
}

function failedCreationErrorCode(message: SessionOutboundMessage): string | undefined {
  if (message.type === "status" && message.payload.status === "agent_create_failed")
    return message.payload.errorCode as string | undefined;
  if (message.type === "agent.create.response" && message.payload.creation?.phase === "failed")
    return message.payload.creation.errorCode;
  throw new Error(`Expected a failed agent creation, got ${JSON.stringify(message)}`);
}

test.each(agentCreationRpcs)(
  "$type (idempotencyKey=$idempotencyKey) creates an agent with a tool policy",
  async ({ type, idempotencyKey }) => {
    const directory = await mkdtemp(join(tmpdir(), "creation-tool-policy-"));
    const daemon = await createCreationDaemon();
    const peer = await connectCreationPeer(daemon.port);
    try {
      const result = await peer.request({
        type,
        requestId: "tool-policy",
        ...(idempotencyKey ? { idempotencyKey } : {}),
        config: {
          provider: "codex",
          cwd: directory,
          toolPolicy: { preapproved: [{ kind: "tool", name: "bash" }], unmatched: "deny" },
        },
      });
      expect(createdAgentProvider(result)).toBe("codex");
    } finally {
      peer.close();
      await daemon.close();
      await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  60000,
);

const providerFailures = [
  { providerOptions: { effort: "unknown" }, errorCode: "provider_options_invalid" },
  { providerOptions: undefined, errorCode: "unknown" },
];

test.each(
  agentCreationRpcs.flatMap(({ type, idempotencyKey }) =>
    providerFailures.map((failure) => ({ type, idempotencyKey, ...failure })),
  ),
)(
  "$type (idempotencyKey=$idempotencyKey) reports $errorCode when the provider fails",
  async ({ type, idempotencyKey, providerOptions, errorCode }) => {
    const directory = await mkdtemp(join(tmpdir(), "creation-provider-error-"));
    const daemon = await createCreationDaemon();
    if (!providerOptions) daemon.codex.failAlways("initialize", "Provider crashed");
    const peer = await connectCreationPeer(daemon.port);
    try {
      const result = await peer.request({
        type,
        requestId: "provider-error",
        ...(idempotencyKey ? { idempotencyKey } : {}),
        config: { provider: "codex", cwd: directory, providerOptions },
      });
      expect(failedCreationErrorCode(result)).toBe(errorCode);
    } finally {
      peer.close();
      await daemon.close();
      await rm(directory, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
    }
  },
  60000,
);

test("a keyed creation without a prompt that a shutdown interrupts after the agent is saved completes when retried", async () => {
  const root = await mkdtemp(join(tmpdir(), "creation-shutdown-"));
  const cwd = join(root, "project");
  await mkdir(cwd);
  const key = "hub-conversation-issue-1";
  const createRequest = (requestId: string) => ({
    type: "create_agent_request" as const,
    requestId,
    idempotencyKey: key,
    config: { provider: "codex", cwd },
  });
  const first = await createCreationDaemon({ paseoHomeRoot: root, workDir: cwd });
  let second: TestDaemon | undefined;
  let stopped: Promise<void> | undefined;
  try {
    const peer = await connectCreationPeer(first.port);
    first.codex.hold(START);
    const interrupted = peer.request(createRequest("before-stop"));
    await first.codex.arrived(START);
    stopped = first.close();
    await delay(300);
    first.codex.release(START);
    expect(await interrupted).toMatchObject({
      type: "status",
      payload: { status: "agent_create_failed", error: "Agent manager is shutting down" },
    });
    peer.close();
    await stopped;

    second = await createCreationDaemon({ paseoHomeRoot: root, workDir: cwd });
    const retryPeer = await connectCreationPeer(second.port);
    const retried = await retryPeer.request(createRequest("after-restart"));
    retryPeer.close();
    expect(retried).toMatchObject({ type: "status", payload: { status: "agent_created" } });
  } finally {
    first.codex.release(START);
    await second?.close();
    await (stopped ?? first.close());
    await rm(root, { recursive: true, force: true, maxRetries: 3, retryDelay: 100 });
  }
}, 60000);
