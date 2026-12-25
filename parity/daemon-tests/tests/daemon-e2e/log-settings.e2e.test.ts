// The port's own test of the settings for the log. Both daemons have to pass it. What a line says is not compared, only
// which lines there are, how they look and where they go.
import { existsSync } from "node:fs";
import { readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { afterEach, expect, test } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { TestDaemon } from "../../support/daemon-program.ts";

let daemon: TestDaemon | undefined;

afterEach(async () => {
  await daemon?.close();
  daemon = undefined;
});

async function start(log?: object, env?: Record<string, string>): Promise<TestDaemon> {
  daemon = await TestDaemon.start({ config: { ...(log && { log }) }, env });
  return daemon;
}

const read = (file: string) => readFile(path.join(daemon!.paseoHome, file), "utf8");

/** The lines that the worker wrote, without those of the supervisor and those about the end. */
async function written(file = "daemon.log"): Promise<string[]> {
  const lines = (await read(file)).split("\n").filter((line) => line !== "");
  return lines.filter((line) => !/"name":"(DaemonRunner|supervisor|DaemonWorker|worker)"/.test(line));
}

test("the log says in JSON what the worker does", async () => {
  await start();
  await expect.poll(async () => (await written()).length).toBeGreaterThan(0);
  for (const line of await written()) expect(JSON.parse(line)).toBeTypeOf("object");
});

test("only what is important enough is written", async () => {
  await start({ level: "trace", console: { level: "error" } });
  const client = new DaemonClient({ url: daemon!.url });
  await client.connect();
  await client.close();
  expect(await written()).toEqual([]);
  // The supervisor always says what it does.
  expect(await read("daemon.log")).toContain("Spawning worker");
});

test("the variables count before the file", async () => {
  await start({ level: "error" }, { PASEO_LOG: "info" });
  await expect.poll(async () => (await written()).length).toBeGreaterThan(0);
  await daemon!.close();
  await start({ level: "info" }, { PASEO_LOG_LEVEL: "FATAL", PASEO_LOG: "info" });
  expect(await written()).toEqual([]);
});

test("the lines can be for people", async () => {
  await start({ format: "pretty" });
  await expect.poll(async () => (await written()).length).toBeGreaterThan(0);
  const [line] = await written();
  expect(() => JSON.parse(line!)).toThrow();
  expect(line).toContain("\u001b[");
  expect(line).toContain("INFO");
});

test("the log can be somewhere else and has a limit", async () => {
  const file = { path: "logs/own.txt", rotate: { maxSize: "200b", maxFiles: 1 } };
  await start({ file }, { PASEO_LOG_ROTATE_SIZE: "1g", PASEO_LOG_FILE_PATH: "nowhere.log" });
  await expect.poll(async () => (await readdir(path.join(daemon!.paseoHome, "logs"))).length).toBeGreaterThan(1);
  const full = (await readdir(path.join(daemon!.paseoHome, "logs"))).filter((name) => /own\.txt(\.1)?$/.test(name));
  expect(full).toContain("own.txt");
  expect(full).toHaveLength(2);
  for (const name of ["daemon.log", "nowhere.log"]) expect(existsSync(path.join(daemon!.paseoHome, name))).toBe(false);
});

test("the daemon does not start with settings that make no sense", async () => {
  await expect(start({ level: "loud" })).rejects.toThrow();
  await expect(start({ files: {} })).rejects.toThrow();
});

test("other settings for the log need a restart", async () => {
  await start({ level: "info" }, { PASEO_LOG_FORMAT: "json" });
  const client = new DaemonClient({ url: daemon!.url });
  await client.connect();
  const log = { level: "warn", format: "pretty", file: { path: "own.log" } };
  await writeFile(path.join(daemon!.paseoHome, "config.json"), JSON.stringify({ version: 1, log }));
  const reloaded = await client.reloadDaemonConfig();
  expect(reloaded.restartRequiredPaths).toEqual(expect.arrayContaining(["log.file.path", "log.level"]));
  expect(reloaded.overrideControlledPaths).toEqual(["log.format"]);
  await client.close();
});
