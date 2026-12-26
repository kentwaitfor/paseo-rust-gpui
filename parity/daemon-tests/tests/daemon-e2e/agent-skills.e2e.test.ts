// The skills that a daemon installs for agent programs, always in the home folder that the test made.
import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, expect, test } from "vitest";
import { DaemonClient } from "../../support/daemon-client.ts";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

const SKILLS = ["paseo", "paseo-advisor", "paseo-committee", "paseo-handoff", "paseo-help", "paseo-plugin"];
const ROOTS = [".agents/skills", ".claude/skills", ".gemini/config/skills"];
const all = { mode: "all" } as const;
const custom = (...skills: string[]) => ({ mode: "custom", skills }) as const;

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(() => ctx?.cleanup());

const inHome = (...parts: string[]) => path.join(ctx.daemon.userHome, ...parts);
const names = async (folder: string) => (existsSync(inHome(folder)) ? (await readdir(inHome(folder))).sort() : []);
const installed = () => Promise.all([...ROOTS, ".codex/skills"].map(names));
const kinds = (ops: { kind: string; name: string }[]) => ops.map(({ kind, name }) => `${kind} ${name}`);

async function saved() {
  const file = inHome(".paseo/config.json");
  return existsSync(file) ? JSON.parse(await readFile(file, "utf8")).agents?.skills?.selection : undefined;
}

test("installs all skills, the same files as the original", async () => {
  const before = await ctx.client.getAgentSkillsStatus();
  expect(before).toMatchObject({ state: "not-installed", available: SKILLS, installed: [], selection: all });
  expect(kinds(before.ops)).toEqual(SKILLS.map((name) => `add ${name}`));

  const after = await ctx.client.saveAgentSkillsSelection(all);
  expect(after).toMatchObject({ state: "up-to-date", ops: [], installed: SKILLS, confirmationRequired: null });
  expect(await installed()).toEqual([SKILLS, SKILLS, SKILLS, []]);
  expect(await saved()).toEqual(all);
  const own = fileURLToPath(new URL("../skills", import.meta.resolve("@getpaseo/server")));
  for (const root of ROOTS) {
    for (const name of SKILLS) {
      const file = await readFile(inHome(root, name, "SKILL.md"), "utf8");
      expect(file).toBe(await readFile(path.join(own, name, "SKILL.md"), "utf8"));
    }
  }
  // The whole text, because both daemons keep this file.
  const help = inHome(".agents/skills/paseo-help");
  const sum = createHash("sha256").update(await readFile(path.join(help, "SKILL.md"))).digest("hex");
  const list = await readFile(path.join(help, ".paseo-managed-files.json"), "utf8");
  expect(list).toBe(`${JSON.stringify({ version: 1, files: { "SKILL.md": sum } }, null, 2)}\n`);
});

test("asks before it removes a skill, and tells other clients about a new selection", async () => {
  await ctx.client.saveAgentSkillsSelection(custom("paseo-help", " paseo ", "unknown", "paseo"));
  const chosen = custom("paseo", "paseo-help", "unknown");
  expect(await saved()).toEqual(chosen);
  expect((await ctx.client.getDaemonConfig()).config.skills).toEqual({ selection: chosen });

  await mkdir(inHome(".claude/skills/paseo-loop"));
  await mkdir(inHome(".claude/skills/mine"));
  const asked = await ctx.client.saveAgentSkillsSelection(custom("paseo"), ["paseo-help"]);
  expect(asked.confirmationRequired).toEqual({ removals: ["paseo-help", "paseo-loop"] });
  expect(asked).toMatchObject({ state: "drift", selection: chosen, installed: ["paseo", "paseo-help", "paseo-loop"] });
  expect(kinds(asked.ops)).toEqual(["delete paseo-loop"]);

  const told: string[] = [];
  const other = new DaemonClient({ url: ctx.daemon.url });
  await other.connect();
  other.on("status", (message) => told.push(JSON.stringify(message)));
  await other.observeEvents(["status.daemon_config_changed"]).ready;
  const done = await ctx.client.saveAgentSkillsSelection(custom("paseo"), ["paseo-help", "paseo-loop"]);
  expect(done).toMatchObject({ state: "up-to-date", confirmationRequired: null, selection: custom("paseo") });
  await expect.poll(() => told.join()).toContain('"skills":{"selection":{"mode":"custom","skills":["paseo"]}}');
  await other.close();
  expect(await installed()).toEqual([["paseo"], ["mine", "paseo"], ["paseo"], []]);
  expect(await names(".agents")).toEqual(["skills"]);
});

test("repairs skills, keeps what the user added, and uninstalls them", async () => {
  await ctx.client.saveAgentSkillsSelection(custom("paseo"));
  await writeFile(inHome(".claude/skills/paseo/SKILL.md"), "edited");
  await writeFile(inHome(".claude/skills/paseo/mine.md"), "mine");
  await rm(inHome(".agents/skills"), { recursive: true });
  expect(kinds((await ctx.client.getAgentSkillsStatus()).ops)).toEqual(["add paseo"]);
  const repaired = await ctx.client.reconcileAgentSkills();
  expect(repaired).toMatchObject({ state: "up-to-date", ops: [] });
  expect(await readFile(inHome(".claude/skills/paseo/SKILL.md"), "utf8")).toContain("name: paseo");
  expect(await readFile(inHome(".claude/skills/paseo/mine.md"), "utf8")).toBe("mine");

  const gone = await ctx.client.uninstallAgentSkills();
  expect(gone).toMatchObject({ state: "not-installed", installed: [], selection: custom("paseo") });
  expect(await installed()).toEqual([[], [], [], []]);
});

test("changes nothing if one folder cannot be written to", async () => {
  await writeFile(inHome(".gemini"), "a file");
  await expect(ctx.client.saveAgentSkillsSelection(all)).rejects.toThrow("ENOTDIR: not a directory");
  expect(await installed()).toEqual([[], [], [], []]);
  expect(await saved()).toBeUndefined();
  expect(await ctx.client.getAgentSkillsStatus()).toMatchObject({ state: "not-installed", selection: all });
});

test("takes over the selection of an older app once", async () => {
  const first = await ctx.client.importLegacyAgentSkillsSelection(custom("paseo"));
  expect(first).toMatchObject({ imported: true, selection: custom("paseo") });
  const second = await ctx.client.importLegacyAgentSkillsSelection(all);
  expect(second).toMatchObject({ imported: false, selection: custom("paseo") });
  expect(await installed()).toEqual([[], [], [], []]);
});

test("a daemon that starts repairs installed skills, and neither removes one nor installs the first", async () => {
  // Nothing is there after the first start.
  expect(await installed()).toEqual([[], [], [], []]);
  const home = await mkdtemp(path.join(os.tmpdir(), "paseo-agent-skills-"));
  const file = (...parts: string[]) => path.join(home, ...parts, "SKILL.md");
  for (const name of ["paseo", "paseo-loop"]) {
    await mkdir(path.dirname(file(".claude/skills", name)), { recursive: true });
    await writeFile(file(".claude/skills", name), "old");
  }
  await mkdir(path.join(home, ".paseo"));
  const config = { version: 1, agents: { skills: { selection: custom("paseo") } } };
  await writeFile(path.join(home, ".paseo", "config.json"), JSON.stringify(config));
  const second = await createDaemonTestContext({ paseoHomeRoot: home });
  try {
    await expect.poll(() => existsSync(file(".gemini/config/skills", "paseo"))).toBe(true);
    const status = await second.client.getAgentSkillsStatus();
    expect(status).toMatchObject({ state: "drift", installed: ["paseo", "paseo-loop"] });
    expect(kinds(status.ops)).toEqual(["delete paseo-loop"]);
    expect(await readFile(file(".claude/skills", "paseo"), "utf8")).toContain("name: paseo");
  } finally {
    await second.cleanup();
    await rm(home, { recursive: true, force: true });
  }
});
