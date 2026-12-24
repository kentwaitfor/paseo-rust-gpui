import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { compare, describe } from "./compare.ts";
import { captureFolder } from "./daemon.ts";
import { type Frame, innerMessage, isObject } from "./frames.ts";
import { normalize, type Normalized } from "./normalize.ts";
import type { Recording } from "./record.ts";
import { MASK_RULES } from "./rules.ts";
import { scenarios } from "./scenarios/index.ts";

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
