// From Paseo 0.22.4, packages/server/src/server/websocket-server.daemon-password.test.ts. Changed are the setup and how
// the file is read. The network tunnels and the agents' tools are left out, because later phases build them. So are the
// tests that reach into Paseo's own code.
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { hashSync } from "bcryptjs";
import { afterEach, describe, expect, test } from "vitest";
import { WebSocket } from "ws";
import { DaemonClient } from "../support/daemon-client.ts";
import { TestDaemon, type TestDaemonOptions } from "../support/daemon-program.ts";
import { readOwnerEndpointFromHome } from "../support/owner-request.ts";

function waitForClose(ws: WebSocket, timeoutMs = 5_000): Promise<{ code: number; reason: string }> {
  return new Promise((resolve, reject) => {
    if (ws.readyState === WebSocket.CLOSED) {
      resolve({ code: 0, reason: "" });
      return;
    }
    const timer = setTimeout(() => {
      reject(new Error("Timed out waiting for WebSocket close"));
    }, timeoutMs);
    ws.once("close", (code, reason) => {
      clearTimeout(timer);
      resolve({ code, reason: reason.toString("utf8") });
    });
  });
}

function openRawWs(url: string): Promise<WebSocket> {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(url);
    ws.once("open", () => resolve(ws));
    ws.once("error", reject);
  });
}

async function rawHello(
  ws: WebSocket,
  hello: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("Timed out waiting for server_info")), 5_000);
    const onMessage = (raw: WebSocket.RawData) => {
      const parsed = JSON.parse(raw.toString("utf8")) as {
        type: string;
        message?: { type: string; payload?: Record<string, unknown> };
      };
      if (parsed.type === "session" && parsed.message?.type === "status") {
        clearTimeout(timer);
        ws.off("message", onMessage);
        resolve(parsed.message.payload ?? {});
      }
    };
    ws.on("message", onMessage);
    ws.send(JSON.stringify(hello));
  });
}

async function waitForCondition(predicate: () => boolean, timeoutMs = 5_000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (predicate()) return;
    await new Promise((resolve) => setTimeout(resolve, 25));
  }
  throw new Error("Timed out waiting for condition");
}

describe("live daemon password management and session eviction", () => {
  const daemons: TestDaemon[] = [];

  afterEach(async () => {
    while (daemons.length > 0) await daemons.pop()!.close();
  });

  async function start(options: TestDaemonOptions): Promise<TestDaemon & { ownerEndpoint: string }> {
    const daemon = await TestDaemon.start(options);
    daemons.push(daemon);
    return Object.assign(daemon, { ownerEndpoint: await readOwnerEndpointFromHome(daemon.paseoHome) });
  }

  function savedPassword(daemon: TestDaemon): string | undefined {
    const saved = JSON.parse(readFileSync(path.join(daemon.paseoHome, "config.json"), "utf8"));
    return saved.daemon?.auth?.password;
  }

  test("sets, changes, and removes password live with targeted eviction, HTTP/MCP enforcement, and IPC recovery", async () => {
    const testDaemon = await start({ mcpEnabled: true });
    const wsUrl = `ws://127.0.0.1:${testDaemon.port}/ws`;
    const httpBase = `http://127.0.0.1:${testDaemon.port}`;

    // 1. Connect IPC client BEFORE any password exists.
    const localClient = new DaemonClient({
      url: wsUrl,
      clientId: "local-desktop",
      socketPath: testDaemon.ownerEndpoint,
      reconnect: { enabled: false },
    });
    await localClient.connect();
    const localEvents = localClient.observeEvents(["status.server_info"]);
    await localEvents.ready;
    expect(localClient.getLastServerInfoMessage()?.localCredentialAuth).toBe(true);
    expect(localClient.getLastServerInfoMessage()?.passwordConfigured).toBe(false);
    expect(localClient.getLastServerInfoMessage()?.features?.daemonPasswordManagement).toBe(true);

    // 2. Connect remote Client A (caller) and remote Client B (victim) without a password.
    const clientA = new DaemonClient({
      url: wsUrl,
      clientId: "remote-a",
      reconnect: { enabled: false },
    });
    await clientA.connect();
    const clientAEvents = clientA.observeEvents(["status.server_info"]);
    await clientAEvents.ready;
    expect(clientA.getLastServerInfoMessage()?.localCredentialAuth).toBe(false);

    const clientBWs = await openRawWs(wsUrl);
    await rawHello(clientBWs, {
      type: "hello",
      clientId: "remote-b",
      clientType: "browser",
      protocolVersion: 1,
    });
    const clientBClosePromise = waitForClose(clientBWs);

    // 3. Open Client C then drop its socket so it sits in the 90s retained externalSessionsByKey table.
    const clientCWs = await openRawWs(wsUrl);
    await rawHello(clientCWs, {
      type: "hello",
      clientId: "remote-c-retained",
      clientType: "browser",
      protocolVersion: 1,
    });
    clientCWs.close();
    await waitForClose(clientCWs);

    // 4. Client A sets a password live.
    const setResult = await clientA.setDaemonPassword({ password: "initial-password-123" });
    expect(setResult.passwordConfigured).toBe(true);
    // Client B (active) and Client C (retained in 90s grace window) were both evicted; Client A and Local survived.
    expect(setResult.disconnectedSessionCount).toBe(2);

    // Client B is immediately closed with 4401.
    const closeB = await clientBClosePromise;
    expect(closeB).toEqual({ code: 4401, reason: "Password required" });

    // Client A and localClient both stay alive and receive live server_info updates!
    await waitForCondition(
      () =>
        clientA.getLastServerInfoMessage()?.passwordConfigured === true &&
        localClient.getLastServerInfoMessage()?.passwordConfigured === true,
    );

    // Daemon status reports passwordConfigured=true, passwordManagedByEnv=false.
    const statusAfterSet = await localClient.getDaemonStatus({ includeProviders: false });
    expect(statusAfterSet.passwordConfigured).toBe(true);
    expect(statusAfterSet.passwordManagedByEnv).toBe(false);

    // Persisted config.json now contains a bcrypt hash.
    expect(savedPassword(testDaemon)).toMatch(/^\$2[aby]\$12\$/);

    // HTTP /api/status and /_internal/mcp/agents enforce the new password immediately with zero restart.
    const unauthStatus = await fetch(`${httpBase}/api/status`);
    expect(unauthStatus.status).toBe(401);
    const authStatus = await fetch(`${httpBase}/api/status`, {
      headers: { Authorization: "Bearer initial-password-123" },
    });
    expect(authStatus.status).toBe(200);
    const authStatusJson = (await authStatus.json()) as {
      passwordConfigured?: boolean;
      passwordManagedByEnv?: boolean;
    };
    expect(authStatusJson.passwordConfigured).toBe(true);
    expect(authStatusJson.passwordManagedByEnv).toBe(false);

    const unauthMcp = await fetch(`${httpBase}/_internal/mcp/agents`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: "{}",
    });
    expect(unauthMcp.status).toBe(401);

    // Evicted Client B cannot reconnect without the new password.
    const rejectedWs = await openRawWs(wsUrl);
    const rejectedClose = waitForClose(rejectedWs);
    rejectedWs.send(
      JSON.stringify({
        type: "hello",
        clientId: "remote-b",
        clientType: "browser",
        protocolVersion: 1,
      }),
    );
    expect(await rejectedClose).toEqual({ code: 4401, reason: "Password required" });

    // 5. Reconnect Client B with the new password, then change password from Client A.
    const clientB2Ws = await openRawWs(wsUrl);
    await rawHello(clientB2Ws, {
      type: "hello",
      clientId: "remote-b",
      clientType: "browser",
      protocolVersion: 1,
      auth: { kind: "password", password: "initial-password-123" },
    });
    const clientB2Close = waitForClose(clientB2Ws);

    // Remote Client A must supply valid currentPassword.
    await expect(
      clientA.setDaemonPassword({ password: "changed-password-456" }),
    ).rejects.toMatchObject({ code: "current_password_required" });
    await expect(
      clientA.setDaemonPassword({
        password: "changed-password-456",
        currentPassword: "wrong-password",
      }),
    ).rejects.toMatchObject({ code: "incorrect_password" });

    const changeResult = await clientA.setDaemonPassword({
      password: "changed-password-456",
      currentPassword: "initial-password-123",
    });
    expect(changeResult.passwordConfigured).toBe(true);
    expect(changeResult.disconnectedSessionCount).toBe(1);
    expect(await clientB2Close).toEqual({ code: 4401, reason: "Incorrect password" });

    // 6. IPC client can recover (change and remove) without currentPassword!
    const recoverResult = await localClient.setDaemonPassword({
      password: "local-recovered-789",
    });
    expect(recoverResult.passwordConfigured).toBe(true);
    // Client A was remote so local recovery evicted Client A too.
    expect(recoverResult.disconnectedSessionCount).toBe(1);

    const removeResult = await localClient.setDaemonPassword({ password: null });
    expect(removeResult.passwordConfigured).toBe(false);
    expect(removeResult.disconnectedSessionCount).toBe(0);

    await waitForCondition(
      () => localClient.getLastServerInfoMessage()?.passwordConfigured === false,
    );
    expect(savedPassword(testDaemon)).toBeUndefined();

    // Unauthenticated HTTP and WebSocket connections work again without restart.
    const openStatus = await fetch(`${httpBase}/api/status`);
    expect(openStatus.status).toBe(200);

    const openWs = await openRawWs(wsUrl);
    const openInfo = await rawHello(openWs, {
      type: "hello",
      clientId: "remote-open-again",
      clientType: "browser",
      protocolVersion: 1,
    });
    expect(openInfo.passwordConfigured).toBe(false);

    openWs.close();
    await clientA.close();
    await localClient.close();
  }, 30_000);

  test("applies disk daemon.auth.password edits live on daemon.config.reload and evicts remote sessions", async () => {
    const testDaemon = await start({});
    const wsUrl = testDaemon.url;

    const localClient = new DaemonClient({
      url: wsUrl,
      clientId: "local-cli",
      socketPath: testDaemon.ownerEndpoint,
      reconnect: { enabled: false },
    });
    await localClient.connect();
    const localEvents = localClient.observeEvents(["status.server_info"]);
    await localEvents.ready;

    const remoteWs = await openRawWs(wsUrl);
    await rawHello(remoteWs, {
      type: "hello",
      clientId: "remote-before-reload",
      clientType: "browser",
      protocolVersion: 1,
    });
    const remoteClose = waitForClose(remoteWs);

    const file = path.join(testDaemon.paseoHome, "config.json");
    const persisted = JSON.parse(readFileSync(file, "utf8"));
    const auth = { password: hashSync("reloaded-secret-123", 12) };
    writeFileSync(file, JSON.stringify({ ...persisted, daemon: { ...persisted.daemon, auth } }));

    const reloadResult = await localClient.reloadDaemonConfig();
    expect(reloadResult.appliedPaths).toContain("daemon.auth.password");
    expect(reloadResult.restartRequiredPaths).not.toContain("daemon.auth.password");

    expect(await remoteClose).toEqual({ code: 4401, reason: "Password required" });
    await waitForCondition(() => localClient.getLastServerInfoMessage()?.passwordConfigured === true);

    await localClient.close();
  }, 20_000);

  test("reports passwordManagedByEnv=true and rejects mutations with managed_by_env when PASEO_PASSWORD is set", async () => {
    const testDaemon = await start({ env: { PASEO_PASSWORD: "env-controlled-123" } });
    const wsUrl = `ws://127.0.0.1:${testDaemon.port}/ws`;

    const localClient = new DaemonClient({
      url: wsUrl,
      clientId: "local-env-check",
      socketPath: testDaemon.ownerEndpoint,
      reconnect: { enabled: false },
    });
    await localClient.connect();
    expect(localClient.getLastServerInfoMessage()?.passwordConfigured).toBe(true);
    expect(localClient.getLastServerInfoMessage()?.passwordManagedByEnv).toBe(true);

    await expect(
      localClient.setDaemonPassword({ password: "new-password-456" }),
    ).rejects.toMatchObject({ code: "managed_by_env" });

    await localClient.close();
  }, 20_000);

  test("never merges remote and local_credential sockets sharing a clientId", async () => {
    const testDaemon = await start({});
    const wsUrl = `ws://127.0.0.1:${testDaemon.port}/ws`;
    const sharedClientId = "shared-client-id";
    const setup = new DaemonClient({ url: wsUrl, socketPath: testDaemon.ownerEndpoint, reconnect: { enabled: false } });
    await setup.connect();
    await setup.setDaemonPassword({ password: "initial-secret-123" });
    await setup.close();

    // Remote password-authenticated client connects first with sharedClientId.
    const remoteClient = new DaemonClient({
      url: wsUrl,
      clientId: sharedClientId,
      password: "initial-secret-123",
      reconnect: { enabled: false },
    });
    await remoteClient.connect();
    expect(remoteClient.getLastServerInfoMessage()?.localCredentialAuth).toBe(false);

    // Local client connects with the exact same clientId using local_credential.
    const localClient = new DaemonClient({
      url: wsUrl,
      clientId: sharedClientId,
      socketPath: testDaemon.ownerEndpoint,
      reconnect: { enabled: false },
    });
    await localClient.connect();
    expect(localClient.getLastServerInfoMessage()?.localCredentialAuth).toBe(true);

    // Remote client MUST NOT inherit local trust: omitting currentPassword still fails.
    await expect(
      remoteClient.setDaemonPassword({ password: "hijacked-password" }),
    ).rejects.toMatchObject({ code: "current_password_required" });

    // Local client rotates the password: remote client with same clientId MUST still be evicted.
    const rotated = await localClient.setDaemonPassword({ password: "rotated-secret-456" });
    expect(rotated.disconnectedSessionCount).toBe(1);
    await waitForCondition(() => !remoteClient.isConnected);

    await localClient.close();
    await remoteClient.close();
  }, 20_000);
});
