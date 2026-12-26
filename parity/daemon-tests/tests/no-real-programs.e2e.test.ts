// A machine where every provider and code host has a program, in each place where a daemon or a login shell could find
// it. No daemon and no command of the tests may start one of them, or reach a Paseo that listens at the usual address.
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { chmod, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { HIDDEN_PROGRAMS, refuseRealOnes } from "../../src/programs.ts";
import { runLocalPaseo, runPaseoCli } from "../support/cli.ts";
import { DaemonClient } from "../support/daemon-client.ts";
import { TestDaemon } from "../support/daemon-program.ts";
import { takeOwnEnvironment } from "../support/own-environment.ts";

const PROVIDERS = ["claude", "codex", "opencode", "copilot", "cursor", "pi", "omp", "antigravity"];

/** 192.0.2.1 is nobody's address. */
const ASK_THE_INTERNET = "curl -sS -m 5 https://192.0.2.1";
const COMES_TO_NOBODY = /connect to 127\.0\.0\.1 port 9 /;

let machine: string;
let programs: string;
let starts: string;

beforeAll(async () => {
  // Not in the folder for temporary files, which is where stand-ins are.
  machine = await mkdtemp("/var/tmp/paseo-machine-");
  starts = path.join(machine, "starts.log");
  programs = path.join(machine, "programs");
  const home = path.join(machine, "home");
  for (const folder of [programs, path.join(home, ".local", "bin")]) {
    await mkdir(folder, { recursive: true });
    for (const name of HIDDEN_PROGRAMS) {
      const file = path.join(folder, name);
      await writeFile(file, `#!/bin/sh\necho "${name} $*" >> "${starts}"\necho 9.9.9\n`);
      await chmod(file, 0o755);
    }
  }
  for (const profile of [".profile", ".bash_profile", ".zprofile", ".zshenv"]) {
    await writeFile(path.join(home, profile), `export PATH="${programs}:$PATH"\n`);
  }
  Object.assign(process.env, {
    HOME: home,
    PATH: `${programs}${path.delimiter}${process.env.PATH}`,
    SHELL: "/bin/bash",
    XDG_BIN_HOME: programs,
    CLAUDE_CONFIG_DIR: path.join(home, ".claude"),
    PASEO_HOME: path.join(home, ".paseo"),
  });
});

afterAll(() => rm(machine, { recursive: true, force: true }));

test("the programs of this machine would be noticed, and nothing starts with them", async () => {
  execFileSync("claude", ["--version"]);
  expect(await readFile(starts, "utf8")).toBe("claude --version\n");
  await rm(starts);
  const own = { HOME: os.tmpdir(), PASEO_HOME: os.tmpdir(), PASEO_LISTEN: "127.0.0.1:0" };
  expect(() => refuseRealOnes({ ...own, PATH: process.env.PATH })).toThrow("PATH leads to a real");
  // The environment of each test file.
  takeOwnEnvironment();
  expect(process.env.PATH).not.toContain(programs);
  expect(process.env).not.toHaveProperty("XDG_BIN_HOME");
  expect(process.env).not.toHaveProperty("CLAUDE_CONFIG_DIR");
  expect(process.env).not.toHaveProperty("PASEO_HOME");
  const [program, ...args] = ASK_THE_INTERNET.split(" ");
  expect(spawnSync(program!, args, { encoding: "utf8" }).stderr).toMatch(COMES_TO_NOBODY);
  refuseRealOnes({ ...own, PATH: process.env.PATH });
});

test("nothing starts with the home folder, the Paseo or the port of the user", () => {
  const { homedir } = os.userInfo();
  const own = { HOME: os.tmpdir(), PASEO_HOME: os.tmpdir(), PATH: "" };
  refuseRealOnes(own);
  for (const env of [
    { HOME: undefined },
    { HOME: homedir },
    { PASEO_HOME: path.join(homedir, ".paseo") },
    { PASEO_HOME: path.join(homedir, ".paseo-rs", "inside") },
    { PASEO_LISTEN: "127.0.0.1:6767" },
    { PASEO_HOST: "localhost:6869" },
  ]) {
    expect(() => refuseRealOnes({ ...own, ...env }), JSON.stringify(env)).toThrow("Not started");
  }
});

describe.each([{ original: false }, { original: true }])("daemon (original: $original)", ({ original }) => {
  test("a daemon starts none of them, also not to ask for its version", { timeout: 90_000 }, async () => {
    const daemon = await TestDaemon.start({ original });
    const client = new DaemonClient({ url: daemon.url });
    try {
      await client.connect();
      await client.refreshProvidersSnapshot({ cwd: daemon.workDir });
      await client.getProvidersSnapshot({ cwd: daemon.workDir });
      for (const provider of PROVIDERS) {
        const { diagnostic } = await client.getProviderDiagnostic(provider);
        expect(diagnostic).not.toContain(machine);
      }
      const status = await runPaseoCli({ daemon, args: ["daemon", "status", "--json"] });
      expect(status.exitCode, status.stderr).toBe(0);
    } finally {
      await client.close();
      await daemon.close();
    }
    expect(existsSync(starts) ? await readFile(starts, "utf8") : "").toBe("");
  });

  test("the program of a provider does not reach the internet", { timeout: 60_000 }, async () => {
    const daemon = await TestDaemon.start({ original });
    const client = new DaemonClient({ url: daemon.url });
    try {
      await client.connect();
      const agent = await client.createAgent({ provider: "codex", cwd: daemon.workDir, modeId: "full-access" });
      await client.sendMessage(agent.id, `run: ${ASK_THE_INTERNET} 2>&1`);
      await client.waitForFinish(agent.id, 30_000);
      const { entries } = await client.fetchAgentTimeline(agent.id, { direction: "tail", limit: 0 });
      expect(JSON.stringify(entries)).toMatch(COMES_TO_NOBODY);
    } finally {
      await client.close();
      await daemon.close();
    }
  });
});

test("no command reaches a daemon at the usual address", async () => {
  const home = await mkdtemp(path.join(os.tmpdir(), "paseo-nobody-"));
  try {
    for (const port of [6767, 6869]) {
      const result = await runLocalPaseo(["ls", "--host", `127.0.0.1:${port}`], { PASEO_HOME: home });
      expect(result.exitCode).not.toBe(0);
      expect(result.stderr).toContain(`the tests keep away from port ${port}`);
    }
    // Without a host, a command is for the daemon of this folder, and there is none.
    const status = await runLocalPaseo(["daemon", "status", "--json"], { PASEO_HOME: home });
    expect(JSON.parse(status.stdout)).toMatchObject({ localDaemon: "stopped", connectedDaemon: "not_probed" });
    const stop = await runLocalPaseo(["daemon", "stop", "--json"], { PASEO_HOME: home });
    expect(JSON.parse(stop.stdout)).toMatchObject({ action: "not_running", usedLifecycleRpc: false });
    // These start one, which would listen at the usual address.
    for (const args of [["start"], ["daemon", "run"], ["onboard"], []]) {
      const result = await runLocalPaseo(args, { PASEO_HOME: home });
      expect(result.exitCode, args.join(" ")).not.toBe(0);
      expect(result.stderr).toContain("Not started");
      expect(existsSync(path.join(home, "paseo.pid"))).toBe(false);
    }
  } finally {
    await rm(home, { recursive: true, force: true });
  }
});
