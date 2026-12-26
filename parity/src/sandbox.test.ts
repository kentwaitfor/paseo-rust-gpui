import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import { chmodSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type AddressInfo } from "node:net";
import os from "node:os";
import path from "node:path";
import { after, test } from "node:test";
import { Daemon, type DaemonProgram } from "./daemon.ts";
import { HOME, isInSandbox, sandboxed, sandboxRules } from "./sandbox.ts";
import { World } from "./world.ts";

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

test("a daemon in the sandbox cannot start a provider's program", { skip }, async () => {
  const marker = path.join(folder, "started");
  writeFileSync(path.join(folder, "opencode"), `#!/bin/sh\n/usr/bin/touch '${marker}'\n`);
  chmodSync(path.join(folder, "opencode"), 0o755);
  // It listens only after it has tried to start the provider's program, through a shell with a PATH of its own.
  const main = `
    require("node:child_process").spawnSync("/bin/sh", ["-c", "PATH=${folder}; opencode"]);
    new (require("ws").WebSocketServer)({ host: "127.0.0.1", port: process.env.PASEO_LISTEN.split(":")[1] });`;
  const program: DaemonProgram = { name: "daemon", command: process.execPath, args: ["-e", main], cwd: import.meta.dirname };
  const start = async (one: DaemonProgram) => {
    const daemon = await Daemon.start(one, { userHome: folder, logFile: path.join(folder, "log") });
    await daemon.stop();
  };
  await start(sandboxed(program, folder));
  assert.equal(existsSync(marker), false);
  // Without the sandbox, the same daemon does start it.
  await start(program);
  assert.equal(existsSync(marker), true);
});

test("a script that opens the app continues in the sandbox and can save its results", { skip }, () => {
  // Below the home folder, where nothing else can be written.
  const results = mkdtempSync(path.join(import.meta.dirname, "..", "sandbox-results-"));
  try {
    const script = path.join(folder, "script.ts");
    writeFileSync(script, `
      import { writeFileSync } from "node:fs";
      import { continueInSandbox, isInSandbox } from ${JSON.stringify(path.join(import.meta.dirname, "sandbox.ts"))};
      continueInSandbox(${JSON.stringify(results)});
      writeFileSync(${JSON.stringify(path.join(results, "result"))}, JSON.stringify([isInSandbox(), ...process.argv.slice(2)]));
      process.exit(3);`);
    assert.equal(spawnSync(process.execPath, [script, "--only", "one"], { stdio: "inherit" }).status, 3);
    assert.deepEqual(JSON.parse(readFileSync(path.join(results, "result"), "utf8")), [true, "--only", "one"]);
  } finally {
    rmSync(results, { recursive: true, force: true });
  }
});

test("the daemon of a world runs in the sandbox", { skip }, async () => {
  const marker = path.join(folder, "allowed");
  const main = `
    let allowed = true;
    try {
      require("node:fs").accessSync(require("node:os").userInfo().homedir, require("node:fs").constants.W_OK);
    } catch {
      allowed = false;
    }
    require("node:fs").writeFileSync(${JSON.stringify(marker)}, String(allowed));
    new (require("ws").WebSocketServer)({ host: "127.0.0.1", port: process.env.PASEO_LISTEN.split(":")[1] });`;
  const program: DaemonProgram = { name: "daemon", command: process.execPath, args: ["-e", main], cwd: import.meta.dirname };
  const world = await World.create(program, `sandbox-test-${process.pid}`);
  await world.dispose();
  rmSync(world.root, { recursive: true, force: true });
  assert.equal(readFileSync(marker, "utf8"), "false");
});
