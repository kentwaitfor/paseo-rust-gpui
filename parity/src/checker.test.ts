import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { unexplained } from "./allowances.ts";
import { compare, describe } from "./compare.ts";
import { captureFolder } from "./daemon.ts";
import { type Frame, innerMessage, isObject } from "./frames.ts";
import { normalize, type Normalized } from "./normalize.ts";
import { refuseRealOnes, systemPrograms, withoutProviders } from "./programs.ts";
import type { Recording } from "./record.ts";
import { MASK_RULES } from "./rules.ts";
import { scenarios } from "./scenarios/index.ts";
import { finishedFileNames } from "./world.ts";

/** Both sets are tested on either system: only recording needs the right one. */
const SETS = [captureFolder("linux"), captureFolder("darwin")];
const CAPTURES = path.dirname(captureFolder());
const load = <T>(scenario: string, file: string): T =>
  JSON.parse(readFileSync(path.join(CAPTURES, scenario, file), "utf8"));
const names = SETS.flatMap((set) => scenarios.map(({ name }) => path.join(path.basename(set), name)));

type Message = { type: string; payload: Record<string, any> };

function daemonMessages(frames: Frame[], type?: string): Message[] {
  return frames
    .filter(({ kind, dir }) => kind === "text" && dir === "daemon")
    .map(({ data }) => innerMessage(data) as unknown as Message)
    .filter((message) => !type || message.type === type);
}

for (const set of SETS) {
  test(`${path.basename(set)}: every scenario has a capture, and nothing else is saved`, () => {
    const folders = readdirSync(set, { withFileTypes: true }).filter((entry) => entry.isDirectory());
    assert.deepEqual(folders.map(({ name }) => name).sort(), scenarios.map(({ name }) => name).sort());
  });
}

for (const name of names) {
  test(`${name}: both recordings of the original give the saved result`, () => {
    const expected = load<Normalized>(name, "expected.json");
    for (const file of ["recording-1.json", "recording-2.json"]) {
      const differences = compare(expected, normalize(load<Recording>(name, file)));
      assert.equal(differences.length, 0, describe(differences));
    }
  });
}

/** Each fault changes the frames in place and returns false if the scenario has nothing to break. */
const FAULTS: Record<string, (frames: Frame[]) => boolean> = {
  "a dropped field": (frames) => {
    const status = daemonMessages(frames, "status")[0];
    return status ? delete status.payload.features : false;
  },
  "changed reply text": (frames) => {
    const text = daemonMessages(frames, "agent_stream").find(
      ({ payload }) => payload.event.item?.type === "assistant_message",
    );
    if (!text) return false;
    text.payload.event.item.text += " ";
    return true;
  },
  "two agent updates in the wrong order": (frames) => {
    const updates = daemonMessages(frames, "agent_update");
    const at = updates.findIndex(
      ({ payload }, i) =>
        updates[i + 1]?.payload.agent.id === payload.agent.id &&
        updates[i + 1]?.payload.agent.status !== payload.agent.status,
    );
    const [first, second] = [updates[at], updates[at + 1]];
    if (!first || !second) return false;
    [first.payload, second.payload] = [second.payload, first.payload];
    return true;
  },
  "a reply that answers the wrong request": (frames) => {
    const [first, second] = daemonMessages(frames).filter(({ payload }) => payload?.requestId);
    if (!first) return false;
    first.payload.requestId = second?.payload.requestId ?? "4a1c9f0e-6a0e-4b8e-9b1d-0f6f1b6f3c11";
    return true;
  },
  "a lost timeline entry": (frames) => {
    const reply = daemonMessages(frames, "fetch_agent_timeline_response").at(-1);
    return reply ? reply.payload.entries.splice(1, 1).length > 0 : false;
  },
  "a lost piece of streamed text": (frames) => {
    const at = frames.findLastIndex((frame) => {
      const message = innerMessage(frame.data) as unknown as Message | null;
      return message?.type === "agent_stream" && message.payload.event.item?.type === "assistant_message";
    });
    return at !== -1 && frames.splice(at, 1).length > 0;
  },
  "a lost piece of terminal output": (frames) => {
    const at = frames.findIndex((frame) => frame.kind === "binary" && frame.dir === "daemon");
    return at !== -1 && frames.splice(at, 1).length > 0;
  },
};

for (const [fault, inject] of Object.entries(FAULTS)) {
  test(`catches ${fault}`, (t) => {
    const tried = names.filter((name) => {
      const recording = load<Recording>(name, "recording-2.json");
      if (!inject(recording.frames)) return false;
      const differences = compare(load<Normalized>(name, "expected.json"), normalize(recording));
      assert.notEqual(differences.length, 0, `${name} did not notice`);
      return true;
    });
    assert.notEqual(tried.length, 0, "no scenario could be given this fault");
    t.diagnostic(`caught in all ${tried.length} scenarios where it applies`);
  });
}

/** One place per distinct field of each daemon message type, so that every field is tried once. */
function* fields(value: unknown, at: string): Generator<{ at: string; change: () => () => void }> {
  if (!isObject(value) && !Array.isArray(value)) return;
  for (const [key, item] of Object.entries(value)) {
    const name = Array.isArray(value) ? `${at}[]` : `${at}.${key}`;
    if (typeof item === "object" && item !== null) yield* fields(item, name);
    else {
      const holder = value as Record<string, unknown>;
      const change = () => {
        holder[key] = typeof item === "string" ? `${item}x` : typeof item === "number" ? item + 1 : "x";
        return () => {
          holder[key] = item;
        };
      };
      yield { at: name, change };
    }
  }
}

for (const name of names) {
  test(`${name}: notices a change to any field the daemon sends`, (t) => {
    const recording = load<Recording>(name, "recording-1.json");
    const expected = JSON.stringify(load<Normalized>(name, "expected.json"));
    const tried = new Set<string>();
    const missed: string[] = [];
    for (const message of daemonMessages(recording.frames)) {
      for (const { at, change } of fields(message, message.type)) {
        if (tried.has(at)) continue;
        tried.add(at);
        const undo = change();
        if (JSON.stringify(normalize(recording)) === expected) missed.push(at);
        undo();
      }
    }
    // The machine's own name is the one value that is hidden whatever it says.
    assert.deepEqual(missed, ["status.payload.hostname"]);
    t.diagnostic(`${tried.size} fields`);
  });
}

test("every masked field is one the recordings need", () => {
  const seen = new Set<string>();
  const visit = (value: unknown, field: string): void => {
    if (Array.isArray(value)) for (const item of value) visit(item, `${field}[]`);
    else if (isObject(value)) for (const [key, item] of Object.entries(value)) visit(item, key);
    else if (typeof value === "string") {
      for (const rule of MASK_RULES) {
        if (rule.fields.includes(field) && value.search(rule.pattern) !== -1) seen.add(`${rule.name} ${field}`);
      }
    }
  };
  for (const name of names) visit(load<Recording>(name, "recording-1.json"), "");
  const unused = MASK_RULES.flatMap((rule) => rule.fields.map((field) => `${rule.name} ${field}`));
  assert.deepEqual(unused.filter((entry) => !seen.has(entry)), []);
});

/** What a check of this scenario on `system` reports once `change` was made to its recording. */
function reported(system: "linux" | "darwin", scenario: string, change: (frames: Frame[]) => void): string[] {
  const at = (platform: NodeJS.Platform) => path.join(path.basename(captureFolder(platform)), scenario);
  const recording = load<Recording>(at(system), "recording-1.json");
  change(recording.frames);
  const [wanted, other] = [system, system === "linux" ? "darwin" : "linux"].map((platform) =>
    load<Normalized>(at(platform as NodeJS.Platform), "expected.json"),
  );
  return unexplained(wanted!, normalize(recording), other!).map(({ where }) => where.split(".").at(-1)!);
}

test("allows another kind of machine, but only one that Paseo knows", () => {
  const as = (kind: unknown) => (frames: Frame[]) => {
    daemonMessages(frames, "status")[0]!.payload.machineKind = kind;
  };
  for (const system of ["linux", "darwin"] as const) {
    assert.deepEqual(reported(system, "01-connect", as("cloud")), []);
    assert.deepEqual(reported(system, "01-connect", as("toaster")), ["machineKind"]);
    assert.deepEqual(reported(system, "01-connect", as(null)), ["machineKind"]);
  }
});

test("allows Git details that the recording was too early for, but only the right ones", () => {
  const git = {
    currentBranch: "main",
    remoteUrl: null,
    isPaseoOwnedWorktree: false,
    isDirty: false,
    aheadBehind: null,
    aheadOfOrigin: null,
    behindOfOrigin: null,
  };
  const github = { featuresEnabled: false, pullRequest: null, error: null };
  const listed = (frames: Frame[]) =>
    daemonMessages(frames, "fetch_workspaces_response")[0]!.payload.entries as Record<string, unknown>[];
  const repo = (frames: Frame[]) => listed(frames).find(({ projectKind }) => projectKind === "git")!;
  const plain = (frames: Frame[]) => listed(frames).find(({ projectKind }) => projectKind !== "git")!;
  const add = (gitRuntime: unknown, githubRuntime: unknown) => (frames: Frame[]) =>
    void Object.assign(repo(frames), { gitRuntime, githubRuntime });
  const { isDirty: _, ...incomplete } = git;

  assert.deepEqual(reported("linux", "02-open-project", add(git, github)), []);
  assert.deepEqual(reported("linux", "02-open-project", add({ ...git, isDirty: true }, github)), ["gitRuntime"]);
  assert.deepEqual(reported("linux", "02-open-project", add(incomplete, github)), ["gitRuntime"]);
  assert.deepEqual(reported("linux", "02-open-project", add(git, null)), ["githubRuntime"]);
  // A folder without Git has none on either system.
  const misplaced = (frames: Frame[]) => void Object.assign(plain(frames), { gitRuntime: git });
  assert.deepEqual(reported("linux", "02-open-project", misplaced), ["gitRuntime"]);
});

test("still notices missing Git details wherever the recording has them", () => {
  const drop = (value: unknown): void => {
    if (Array.isArray(value)) value.forEach(drop);
    if (!isObject(value)) return;
    delete value.gitRuntime;
    Object.values(value).forEach(drop);
  };
  const dropAll = (frames: Frame[]) => daemonMessages(frames).forEach(drop);
  assert.deepEqual(reported("darwin", "02-open-project", dropAll), ["gitRuntime"]);
  assert.equal(reported("darwin", "11-worktree", dropAll).length, 5);
  assert.equal(reported("linux", "11-worktree", dropAll).length, 5);
});

test("a file that is just being written counts under its own name, and one that was left behind is seen", async (t) => {
  const folder = mkdtempSync(path.join(os.tmpdir(), "paseo-parity-files-"));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const unfinished = ".agent.json.63053.1798181281530.4cb69cd1-bfe6-4031-8e9f-ae31db218376.tmp";
  const write = (name: string) => writeFileSync(path.join(folder, name), "{}");

  write(unfinished);
  const names = finishedFileNames(folder, 300);
  setTimeout(() => renameSync(path.join(folder, unfinished), path.join(folder, "agent.json")), 50);
  assert.deepEqual(await names, ["agent.json"]);

  write(unfinished);
  assert.deepEqual(await finishedFileNames(folder, 10), [unfinished, "agent.json"]);
  rmSync(path.join(folder, unfinished));

  write("other.tmp");
  assert.deepEqual(await finishedFileNames(folder, 60_000), ["agent.json", "other.tmp"]);
});

test("a daemon finds every program except those of providers", (context) => {
  const root = mkdtempSync(path.join(os.tmpdir(), "programs-"));
  context.after(() => rmSync(root, { recursive: true, force: true }));
  const [mixed, plain, missing] = ["mixed", "plain", "missing"].map((name) => path.join(root, name)) as [string, string, string];
  for (const file of [path.join(mixed, "copilot"), path.join(mixed, "tool"), path.join(plain, "other")]) {
    mkdirSync(path.dirname(file), { recursive: true });
    writeFileSync(file, `#!/bin/sh\necho "${path.basename(file)}"\n`);
    chmodSync(file, 0o755);
  }
  const PATH = withoutProviders([mixed, plain, missing].join(path.delimiter));
  const folders = PATH.split(path.delimiter);
  assert.deepEqual(folders.slice(1), [plain, missing]);
  assert.ok(!existsSync(path.join(folders[0]!, "copilot")));
  assert.equal(execFileSync(path.join(folders[0]!, "tool")).toString(), "tool\n");
  assert.equal(withoutProviders(mixed), folders[0]);
});

test("the programs for a daemon are Node's and the system's", () => {
  const PATH = systemPrograms();
  assert.equal(execFileSync("node", ["-p", "1 + 1"], { env: { PATH } }).toString(), "2\n");
  const own = { HOME: os.tmpdir(), PASEO_HOME: os.tmpdir() };
  refuseRealOnes({ ...own, PATH });
  assert.throws(() => refuseRealOnes({ ...own, PATH, HOME: os.userInfo().homedir }), /Not started/);
});
