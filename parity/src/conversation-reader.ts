/**
 * Opens a conversation and reads back through it as Paseo's app does. It runs in a thread of its own,
 * because reading a large answer would hold up the measurements beside it.
 */
import { createHash } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { parentPort, workerData } from "node:worker_threads";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import type { WebSocket } from "ws";
import { createClient } from "./world.ts";

/** What the app of Paseo 0.22.4 asks for. The whole last turn comes with it, however long that is. */
const APP_PAGE = { limit: 40, projection: "projected", wholeTurns: true } as const;

export interface Page {
  /** From asking until the client could use the answer. */
  ms: number;
  /** From asking until the last byte was here. */
  arrivedMs: number;
  rows: number;
  /** Stands for all that the page says. */
  digest: string;
}

export interface Reading {
  pages: Page[];
  /** Answers of the daemon that were not a page. */
  refusals: string[];
  /** How often the connection broke. */
  breaks: number;
  /** Why the step did not get to its end. */
  ended?: "time" | "breaks";
  /** How long the list of prompts took, which the app asks for after the first page. */
  promptsMs?: number;
}

export type Step = "open" | "older" | "reopen" | "close";
export interface Order {
  step: Step;
  limitMs: number;
  /** The step ends when the connection has broken so often. */
  breaksLeft: number;
}

type Cursor = { epoch: string; seq: number };

const OLDER_PAGES = 20;
const OPENINGS = 20;

const { url, agentId } = workerData as { url: string; agentId: string };

let client: DaemonClient | null = null;
let isBroken = true;
let lastByteAt = 0;
let oldest: Cursor | null = null;

class OutOfTime extends Error {}
class Broken extends Error {}

/** The first of both that ends. */
async function within<T>(work: Promise<T>, until: number): Promise<T> {
  const stop = new AbortController();
  const late = delay(Math.max(0, until - performance.now()), undefined, { signal: stop.signal }).then(() => {
    throw new OutOfTime();
  });
  late.catch(() => undefined);
  try {
    return await Promise.race([work, late]);
  } finally {
    stop.abort();
  }
}

async function close(): Promise<void> {
  const old = client;
  client = null;
  isBroken = true;
  await old?.close().catch(() => undefined);
}

/** Tries again until the daemon answers, as after a crash. */
async function connect(until: number): Promise<DaemonClient> {
  for (;;) {
    await close();
    const next = createClient(url, {
      clientId: "parity-reader",
      onSocket: (socket: WebSocket) => {
        isBroken = false;
        socket.on("message", () => (lastByteAt = performance.now()));
        socket.on("close", () => {
          if (client === next) isBroken = true;
        });
      },
    });
    client = next;
    try {
      await within(next.connect(), until);
      await within(next.fetchAgents({ subscribe: {} }), until);
      return next;
    } catch (error) {
      if (error instanceof OutOfTime) throw error;
      await delay(100);
    }
  }
}

/** One request. A broken connection is told apart from a refusal of the daemon. */
async function ask<T>(request: (client: DaemonClient) => Promise<T>, until: number): Promise<T> {
  if (!client) throw new Broken();
  const answer = request(client);
  answer.catch(() => undefined);
  const watch = new AbortController();
  const broke = (async () => {
    while (!isBroken) await delay(20, undefined, { signal: watch.signal });
    throw new Broken();
  })();
  broke.catch(() => undefined);
  try {
    return await within(Promise.race([answer, broke]), until);
  } catch (error) {
    if (error instanceof OutOfTime || !isBroken) throw error;
    throw new Broken();
  } finally {
    watch.abort();
  }
}

/** JSON with its fields in order, so that only what it says counts. */
function ordered(value: unknown): string {
  return JSON.stringify(value, (_, part) =>
    part && typeof part === "object" && !Array.isArray(part)
      ? Object.fromEntries(Object.entries(part).sort(([a], [b]) => (a < b ? -1 : 1)))
      : part,
  );
}

async function page(direction: "tail" | "before", until: number): Promise<Page> {
  const from = performance.now();
  const cursor = oldest;
  if (direction === "tail") await ask((client) => client.observeTimeline([agentId]).ready, until);
  const found = await ask(
    (client) =>
      client.fetchAgentTimeline(agentId, {
        ...APP_PAGE,
        direction,
        ...(direction === "before" && cursor ? { cursor } : {}),
        timeout: until - performance.now() + 1_000,
      }),
    until,
  );
  const ms = performance.now() - from;
  const arrivedMs = lastByteAt - from;
  oldest = found.hasOlder ? found.startCursor : null;
  const { entries, hasOlder, hasNewer, startCursor, endCursor, window } = found;
  const said = ordered({ entries, hasOlder, hasNewer, startCursor, endCursor, window });
  return { ms, arrivedMs, rows: entries.length, digest: createHash("sha256").update(said).digest("hex") };
}

async function carryOut({ step, limitMs, breaksLeft }: Order): Promise<Reading> {
  const until = performance.now() + limitMs;
  const reading: Reading = { pages: [], refusals: [], breaks: 0 };
  /** Does something again after each break, as the app does. Returns whether it is done. */
  const insist = async (work: () => Promise<void>): Promise<boolean> => {
    for (;;) {
      try {
        if (isBroken) await connect(until);
        await work();
        return true;
      } catch (error) {
        if (error instanceof OutOfTime) reading.ended = "time";
        else if (error instanceof Broken) {
          reading.breaks += 1;
          if (reading.breaks < breaksLeft) continue;
          reading.ended = "breaks";
        } else {
          reading.refusals.push(String(error));
          return true;
        }
        return false;
      }
    }
  };
  const open = async () => {
    reading.pages.push(await page("tail", until));
  };
  if (step === "close") await close();
  if (step === "open" && (await insist(open)) && reading.pages.length > 0) {
    await insist(async () => {
      const from = performance.now();
      await ask((client) => client.listAgentTimelinePrompts(agentId, { timeout: limitMs }), until);
      reading.promptsMs = performance.now() - from;
    });
  }
  if (step === "older") {
    for (let at = 0; at < OLDER_PAGES && oldest; at++) {
      if (!(await insist(async () => void reading.pages.push(await page("before", until))))) break;
    }
  }
  if (step === "reopen") {
    for (let at = 0; at < OPENINGS; at++) {
      await close();
      if (!(await insist(open))) break;
    }
  }
  return reading;
}

parentPort?.on("message", (order: Order) => {
  carryOut(order).then(
    (reading) => parentPort?.postMessage({ reading }),
    (error: unknown) => parentPort?.postMessage({ failure: String(error) }),
  );
});
