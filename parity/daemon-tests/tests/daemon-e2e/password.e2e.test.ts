// This is our own test. It compares the port with Paseo 0.22.4.
import { afterEach, expect, test } from "vitest";
import { WebSocket } from "ws";
import { TestDaemon } from "../../support/daemon-program.ts";

let daemon: TestDaemon | undefined;

afterEach(async () => {
  await daemon?.close();
  daemon = undefined;
});

/** Opens a connection, says `hello` if there is one, and waits for the end. */
function closed(headers: Record<string, string>, hello?: object): Promise<number> {
  const socket = new WebSocket(daemon!.url, { headers });
  if (hello) socket.once("open", () => socket.send(JSON.stringify(hello)));
  return new Promise((resolve, reject) => {
    socket.once("close", resolve);
    socket.once("error", reject);
  });
}

test("the log tells who was refused, and never the password", async () => {
  daemon = await TestDaemon.start({ env: { PASEO_PASSWORD: "made-up-password" } });
  const wrong = { Authorization: "Bearer made-up-mistake" };
  const status = () => daemon!.url.replace("ws:", "http:").replace(/\/ws$/, "/api/status");
  expect((await fetch(status(), { headers: wrong })).status).toBe(401);
  expect(await closed(wrong)).toBe(4401);
  const hello = { type: "hello", clientId: "a", clientType: "cli", protocolVersion: 1 };
  expect(await closed({}, { ...hello, protocolVersion: 0 })).toBe(4003);
  expect(await closed({}, { ...hello, clientId: " ", auth: { kind: "password", password: "made-up-password" } })).toBe(4002);

  for (const line of [
    "Rejected HTTP request with invalid daemon password",
    "Rejected WebSocket connection with invalid daemon password",
    "Rejected hello due to protocol version mismatch",
    "Rejected hello with empty clientId",
  ]) {
    await expect.poll(() => daemon!.log()).toContain(line);
  }
  expect(daemon.log()).toContain("/api/status");
  expect(daemon.log()).not.toContain("made-up");
});

test("a long password can come from outside, and spaces around it do not count", async () => {
  const long = "a".repeat(128);
  daemon = await TestDaemon.start({ env: { PASEO_PASSWORD: ` ${long}\n` } });
  const status = daemon.url.replace("ws:", "http:").replace(/\/ws$/, "/api/status");
  const ask = async (password: string) =>
    (await fetch(status, { headers: { Authorization: `Bearer ${password}` } })).status;
  expect(await ask(long)).toBe(200);
  expect(await ask("a")).toBe(401);
});

test("the daemon does not start with a password in its file that is not hashed", async () => {
  await expect(TestDaemon.start({ config: { daemon: { auth: { password: "made-up-password" } } } })).rejects.toThrow();
});
