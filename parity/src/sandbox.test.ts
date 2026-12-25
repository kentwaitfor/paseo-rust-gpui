import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { chmodSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type AddressInfo } from "node:net";
import os from "node:os";
import path from "node:path";
import { after, test } from "node:test";
import { HOME, isInSandbox, sandboxRules } from "./sandbox.ts";

const skip = process.platform !== "darwin" && "only macOS has this sandbox";
const folder = mkdtempSync(path.join(os.tmpdir(), "sandbox-test-"));
after(() => rmSync(folder, { recursive: true, force: true }));

/** Runs a command in the sandbox, and returns whether it worked and what it printed. */
async function run(rules: string, ...command: string[]): Promise<{ worked: boolean; printed: string }> {
  const child = spawn("/usr/bin/sandbox-exec", ["-p", rules, ...command], { stdio: ["ignore", "pipe", "ignore"] });
  let printed = "";
  child.stdout.on("data", (data) => (printed += data));
  const [code] = await once(child, "close");
  return { worked: code === 0, printed: printed.trim() };
}

test("a provider's program does not start, also not from a shell", { skip }, async () => {
  for (const name of ["claude", "harmless"]) {
    writeFileSync(path.join(folder, name), "#!/bin/sh\necho started\n");
    chmodSync(path.join(folder, name), 0o755);
  }
  const rules = sandboxRules(folder);
  const started = { worked: true, printed: "started" };
  assert.deepEqual(await run(rules, path.join(folder, "harmless")), started);
  assert.deepEqual(await run(rules, "/bin/sh", "-c", path.join(folder, "harmless")), started);
  assert.deepEqual(await run(rules, path.join(folder, "claude")), { worked: false, printed: "" });
  assert.deepEqual(await run(rules, "/bin/sh", "-c", path.join(folder, "claude")), { worked: false, printed: "" });
});

test("the port of the user's own Paseo cannot be reached", { skip }, async () => {
  assert.match(sandboxRules(""), /\(deny network-outbound \(remote tcp "localhost:6767"\)\)/);
  // The user's Paseo may be running, so another port stands in for its own.
  let connections = 0;
  const server = createServer((socket) => {
    connections += 1;
    socket.end();
  });
  await once(server.listen(0, "127.0.0.1"), "listening");
  const { port } = server.address() as AddressInfo;
  const connect = `require("node:net").connect(${port}, "127.0.0.1").on("error", () => process.exit(1)).resume()`;
  assert.equal((await run(sandboxRules(""), process.execPath, "-e", connect)).worked, true);
  assert.equal(connections, 1);
  assert.equal((await run(sandboxRules("", port), process.execPath, "-e", connect)).worked, false);
  assert.equal(connections, 1);
  server.close();
});

test("the user's home folder is safe, also if HOME names another one", { skip }, async () => {
  assert.equal(isInSandbox(), false);
  const module = JSON.stringify(path.join(import.meta.dirname, "sandbox.ts"));
  const ask = `import(${module}).then((it) => console.log(it.HOME, it.isInSandbox()))`;
  const { printed } = await run(sandboxRules(""), "/usr/bin/env", `HOME=${folder}`, process.execPath, "-e", ask);
  assert.equal(printed, `${HOME} true`);
});
