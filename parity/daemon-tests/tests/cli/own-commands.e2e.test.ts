// This is our own test. It compares the port with Paseo 0.22.4: its `start`, `stop`, `restart` and `status` with those of
// `paseo daemon`, on the same daemon.
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, realpath, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { withoutPaseo } from "../../support/cli.ts";
import { localCommand } from "../../support/own-commands.ts";

let root: string;
let home: string;

interface Said {
  code: number | null;
  out: string;
  error: string;
}

async function run(own: boolean, args: string[], more: NodeJS.ProcessEnv = {}): Promise<Said> {
  const env = { ...withoutPaseo(process.env), HOME: root, ...more };
  const at = args[0] === "daemon" ? 2 : 1;
  const place = args.includes("--home") ? [] : ["--home", home];
  const program = localCommand([...args.slice(0, at), ...place, ...args.slice(at)], env, own);
  const child = spawn(program.command, program.args, { cwd: root, env, stdio: ["ignore", "pipe", "pipe"] });
  const said = { out: "", error: "" };
  child.stdout.on("data", (data) => (said.out += data));
  child.stderr.on("data", (data) => (said.error += data));
  const [code] = await once(child, "close");
  return { code, ...said };
}

const paseo = (...args: string[]) => run(false, ["daemon", ...args]);
const ours = (...args: string[]) => run(true, args);

/** Both say the same about something that neither changes. */
async function same(...args: string[]): Promise<Said> {
  const [theirs, own] = [await paseo(...args), await ours(...args)];
  expect(own, args.join(" ")).toEqual(theirs);
  return own;
}

const configure = (listen: string, more = {}) =>
  writeFile(path.join(home, "config.json"), JSON.stringify({ version: 1, daemon: { listen, relay: { enabled: false }, ...more } }));

const lock = async () => JSON.parse(await readFile(path.join(home, "paseo.pid"), "utf8"));

describe.runIf(process.env.PARITY_DAEMON)("the commands of the daemon itself", () => {
  beforeEach(async () => {
    root = await realpath(await mkdtemp(path.join(tmpdir(), "paseo own commands ")));
    home = path.join(root, "data");
    await mkdir(home, { mode: 0o700 });
    await configure("127.0.0.1:0");
  });

  afterEach(async () => {
    await ours("stop", "--force", "--timeout", "5");
    await rm(root, { recursive: true, force: true });
  });

  test("say the same as Paseo's without a daemon", async () => {
    for (const options of [[], ["--json"], ["-q"], ["--quiet"], ["-o", "json"], ["--format=table", "--no-color"]]) {
      expect((await same("status", ...options)).code).toBe(0);
      expect((await same("stop", ...options)).code).toBe(0);
      expect((await same("restart", ...options)).code).toBe(1);
    }
    expect((await same("stop", "--force", "--keep-terminals", "--json")).code).toBe(1);
    await same("stop", "--timeout", "soon");
    await same("stop", "--timeout", "-1", "--json");
    await same("stop", "--home", "");
    await same("stop", "--home", home, "--home", root);
    await same("stop", "nothing");
    await same("stop", "--timeout");
    await same("start", "--host", "127.0.0.1:1");
    await writeFile(path.join(home, "config.json"), "{");
    for (const command of [paseo, ours]) expect((await command("status")).code).toBe(1);
  });

  test("start a daemon that Paseo's commands show, restart and stop", async () => {
    const started = await run(true, ["start", "--json"], { PASEO_LISTEN: "127.0.0.1:1", PASEO_WEB_UI_ENABLED: "1" });
    expect(started.code, started.error).toBe(0);
    const { action, pid, listen, ...places } = JSON.parse(started.out);
    expect({ action, ...places }).toEqual({ action: "started", home, logPath: path.join(home, "daemon.log") });
    expect(await lock()).toMatchObject({ pid, listen });
    expect(existsSync(places.logPath)).toBe(true);
    await same("start");
    await same("start", "--json");
    const seen = await same("status", "--json");
    expect(JSON.parse(seen.out)).toMatchObject({ pid, localDaemon: "running", connectedDaemon: "reachable" });
    await same("status");

    // It does not end with the terminal or the folder of whoever started it.
    const group = execFileSync("ps", ["-o", "pgid=", "-p", String(pid)], { encoding: "utf8" });
    expect(Number(group)).toBe(pid);

    const worker = JSON.parse(seen.out).workerPid;
    const again = JSON.parse((await paseo("restart", "--json")).out);
    expect(again).toMatchObject({ supervisorPid: pid, previousWorkerPid: worker });
    const own = JSON.parse((await ours("restart", "--json")).out);
    expect(Object.keys(own)).toEqual(Object.keys(again));
    expect(own).toMatchObject({ target: again.target, supervisorPid: pid, previousWorkerPid: again.workerPid });
    const text = await ours("restart");
    expect(text.out).toMatch(/^Restarted worker \d+ → \d+ at home .*\. Supervisor launch retained\.\n$/);

    const stopped = await paseo("stop", "--json");
    expect(JSON.parse(stopped.out)).toEqual({ action: "stopped", pid, forced: false, usedLifecycleRpc: false, home });
    expect(existsSync(path.join(home, "paseo.pid"))).toBe(false);
  });

  test("stop in the ways of Paseo", async () => {
    for (const options of [[], ["--force"], ["--keep-terminals"]]) {
      const all = [];
      for (const command of [paseo, ours]) {
        await ours("start");
        const said = await command("stop", "--json", ...options);
        all.push({ ...said, out: said.out.replace(/"pid": \d+/, "") });
      }
      expect(all[1], options.join(" ")).toEqual(all[0]);
    }
  });

  test("kill a daemon that does not end, and all that it started", async () => {
    const { pid } = JSON.parse((await ours("start", "--json")).out);
    const { workerPid } = JSON.parse((await ours("status", "--json")).out);
    process.kill(pid, "SIGSTOP");
    const late = await same("stop", "--timeout", "0.3", "--json");
    expect(JSON.parse(late.error).error.code).toBe("STOP_NOT_CONFIRMED");
    const killed = await ours("stop", "--timeout", "0.3", "--force", "--json");
    expect(JSON.parse(killed.out)).toMatchObject({ action: "stopped", pid, forced: true });
    for (const one of [pid, workerPid]) expect(() => process.kill(one, 0)).toThrow();
  });

  test("need the password only without the user's own socket", async () => {
    await ours("start");
    const { ownerEndpoint, ...open } = await lock();
    expect(ownerEndpoint).toMatch(/\.sock$/);
    await ours("stop");
    const { hashDaemonPassword } = await import("@getpaseo/server/auth");
    await configure("127.0.0.1:0", { auth: { password: await hashDaemonPassword("secret") } });
    await ours("start");
    await same("status");
    const { ownerEndpoint: _, ...without } = await lock();
    expect(Object.keys(without)).toEqual(Object.keys(open));
    await writeFile(path.join(home, "paseo.pid"), JSON.stringify(without));
    // The worker says it in a second place.
    await same("status");
    await rm(path.join(home, "worker-owner-endpoint.json"));
    const states = [];
    for (const password of [undefined, "wrong", "secret"]) {
      const env = { PASEO_PASSWORD: password };
      const [theirs, own] = [await run(false, ["daemon", "status", "--json"], env), await run(true, ["status", "--json"], env)];
      expect(own).toEqual(theirs);
      states.push(JSON.parse(own.out).connectedDaemon);
    }
    expect(states).toEqual(["auth_required", "auth_failed", "reachable"]);
  });
});
