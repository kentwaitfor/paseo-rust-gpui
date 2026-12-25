// Plays random chats to the part of the original app that makes the rows of a chat, and writes down
// the rows. The Rust client has to make the same: see paseo-client/tests/chat.rs.
//
//   node record-chat.mjs <Paseo's source, at the version of the port> <file> [--stories 100] [--seed 1]

import { writeFileSync } from "node:fs";
import { isDeepStrictEqual, parseArgs } from "node:util";

import { coverageOf, plain, sent, World } from "./chats.mjs";
import { buildApp } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "100" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export * from "@/timeline/session-stream-reducers";
  export * from "@/types/stream";
`);

/** Only what differs: how many rows stay at the start and at the end, and what is between them. */
function change(before, now) {
  let start = 0;
  while (start < before.length && start < now.length && isDeepStrictEqual(before[start], now[start])) start += 1;
  let end = 0;
  const most = Math.min(before.length, now.length) - start;
  while (end < most && isDeepStrictEqual(before[before.length - 1 - end], now[now.length - 1 - end])) end += 1;
  return { start, end, rows: now.slice(start, now.length - end) };
}

async function story(seed) {
  const random = randomFrom(seed);
  const world = new World(random);
  await world.start();
  const steps = [];
  let chat = { tail: [], head: [], cursor: undefined };
  let shown = { tail: [], head: [] };
  let isSynced = false;
  let sending = [];
  /** Told by the daemon and not heard yet. */
  let live = [];
  /** Pages on their way. */
  const pages = [];

  const write = (act, came) => {
    const now = { tail: chat.tail.map(plain), head: chat.head.map(plain) };
    steps.push(sent({
      ...act, came, coverage: coverageOf(chat.cursor), settled: change(shown.tail, now.tail),
      live: change(shown.head, now.head),
    }));
    shown = now;
  };
  const placeOf = (effects) => {
    const effect = effects.find(({ type }) => type === "catch_up");
    return effect && [effect.cursor.epoch, effect.cursor.endSeq];
  };

  const hear = (told) => {
    const result = app.processAgentStreamEvent({
      event: sent(told.event), seq: told.seq, epoch: told.epoch, timestamp: new Date(told.timestamp),
      currentTail: chat.tail, currentHead: chat.head, currentCursor: chat.cursor, hasAuthoritativeBaseline: isSynced,
    });
    // The app only takes what changed, also when the event starts the chat anew.
    const tail = result.changedTail ? result.tail : chat.tail;
    const head = result.changedHead ? result.head : chat.head;
    chat = { tail, head, cursor: result.cursorChanged ? (result.cursor ?? undefined) : chat.cursor };
    const confirmed = result.acknowledgedClientMessageIds;
    write({ act: "hear", ...told, isSynced }, {
      confirmed, missingAfter: placeOf(result.sideEffects), tasks: result.taskSnapshot && true,
    });
    sending = sending.filter((id) => !confirmed.includes(id));
  };
  /** Older daemons left some of it out, and also sent entries of the next page. */
  const asOlderDaemon = async (page) => {
    if (random() < 0.3) return { ...page, startCursor: null, endCursor: null };
    const call = page.entries.find(({ item }) => item.type === "tool_call");
    const last = page.entries.at(-1);
    if (call && last && random() < 0.6) {
      // They also split a call over two pages.
      const item = { ...world.call(call.item.callId), name: call.item.name };
      return { ...page, entries: [...page.entries.slice(0, -1), sent({ ...last, item, turnId: call.turnId })] };
    }
    const all = await world.page({ direction: "tail", limit: 0 });
    const next = all.entries.filter(({ seqStart }) => page.endCursor && seqStart > page.endCursor.seq).slice(0, 2);
    return { ...page, entries: [...page.entries, ...next], projection: world.pick(["projected", "canonical"]) };
  };
  const take = (page) => {
    const isReload = page.direction === "tail" && random() < (isSynced ? 0.2 : 0.9);
    if (page.direction === "tail" && random() < 0.1) page.reset = true;
    const running = world.turn && random() < 0.8 ? (world.turn.id ?? null) : undefined;
    const result = app.processTimelineResponse({
      openTurnId: running, payload: sent(page), currentTail: chat.tail, currentHead: chat.head, currentCursor: chat.cursor,
      isInitializing: isReload, hasActiveInitDeferred: isReload, initRequestDirection: "tail",
      sendingClientMessageIds: sending,
    });
    if (result.commit === "apply") {
      const cursor = result.cursorChanged ? (result.cursor ?? undefined) : chat.cursor;
      chat = { tail: result.tail, head: result.head, cursor };
    }
    const confirmed = result.acknowledgedClientMessageIds;
    write({ act: "take", page, isReload, sending, running: running === undefined ? undefined : { turn: running } }, {
      confirmed, missingAfter: placeOf(result.sideEffects),
      hasOlder: { available: true, none: false }[result.older],
    });
    if (page.direction === "tail" || (page.direction === "after" && !page.hasNewer)) isSynced = true;
    sending = sending.filter((id) => !confirmed.includes(id));
  };

  const acts = [
    // The user sends something.
    [1, async () => {
      const clientMessageId = `mine-${++world.prompts}`;
      const timestamp = new Date(world.now());
      const text = world.text();
      const switches = world.maybe(["claude", "codex"], 0.2);
      const message = app.createUserMessage({ clientMessageId, text, timestamp });
      const providerSwitch = switches && app.createPendingProviderSwitchItem({
        clientMessageId, fromProvider: switches[0], toProvider: switches[1], timestamp, toModel: "m",
      });
      const { tail, head } = app.appendSubmittedUserMessage({ tail: chat.tail, head: chat.head, message, providerSwitch });
      chat = { ...chat, tail, head };
      sending = [...sending, clientMessageId];
      write({ act: "send", id: clientMessageId, text, time: timestamp.getTime(), switches });
    }],
    [0.2, async () => {
      const id = world.pick(sending);
      if (!id) return;
      chat = { ...chat, ...app.removeSubmittedUserMessage({ tail: chat.tail, head: chat.head, clientMessageId: id }) };
      sending = sending.filter((own) => own !== id);
      write({ act: "unsend", id });
    }],
    // The daemon gets it, or something from another client.
    [1.2, async () => {
      const mine = sending.length > 0 && random() < 0.8;
      const clientId = mine ? world.pick(sending) : `other-${++world.prompts}`;
      const shownRow = [...chat.tail, ...chat.head].find((item) => item.clientMessageId === clientId);
      if (!world.turn || random() < 0.6) world.startTurn();
      if (random() < 0.1) live.push(await world.tell(world.switch()));
      const messageId = world.pick([clientId, `message ${world.prompts}`, undefined]);
      live.push(await world.tell({
        type: "user_message", text: shownRow?.text ?? world.text(),
        clientMessageId: world.knowsClientIds ? clientId : undefined,
        messageId: world.knowsClientIds ? messageId : world.maybe(messageId ?? clientId, 0.9),
        images: world.maybe([{ id: "i", fileName: "i.png", mimeType: "image/png", size: 1, path: "/i" }], 0.1),
      }));
    }],
    [7, async () => {
      if (!world.turn && random() < 0.9) world.startTurn();
      live.push(await world.tell(world.item(), random() < 0.05 ? world.metrics() : undefined));
    }],
    [0.15, async () => live.push(await world.tell(world.switch()))],
    // A call or something else comes again, or without a number.
    [0.7, async () => {
      const call = [...chat.tail, ...chat.head].findLast((item) => item.payload?.source === "agent");
      const { status, error, detail, metadata, mcp, agentMessage, callId, name } = call?.payload.data ?? {};
      const again = {
        type: "tool_call", callId, name, status, error, detail, mcp, metadata: world.maybe(metadata, 0.7),
        agentMessage: world.maybe(agentMessage ?? { event: "message", sender: { id: "y" }, text: "ho" }, 0.2),
        ...world.pick([{}, {}, {}, { status: "completed", error: null }, { name: "Other" }, { detail: world.detail() }]),
      };
      const item = call && random() < 0.8 ? again : world.item();
      const own = call?.payload.data.provider ?? world.provider;
      const event = { type: "timeline", provider: own, item: sent(item), turnId: call ? call.turnId : world.turn?.id };
      live.push({ event, timestamp: world.now() });
    }],
    // What is told and not kept.
    [1, async () => {
      const { provider } = world;
      const turnId = world.turn?.id;
      const event = world.pick([
        () => ({ type: "turn_started", provider, turnId }),
        () => ({ type: "turn_canceled", provider, turnId, reason: "x" }),
        () => ({ type: "permission_resolved", provider, requestId: "r", resolution: { behavior: "allow" } }),
        () => ({ type: "thread_started", provider, sessionId: "s" }),
      ])();
      live.push({ event, timestamp: world.now() });
    }],
    [0.8, async () => {
      if (!world.turn) return;
      const { provider } = world;
      const turnId = world.turn.id;
      const metrics = world.metrics();
      if (metrics) await world.timeline.stampTurnMetrics(world.scope, metrics, { turnId });
      const event = world.pick([
        { type: "turn_completed", provider, turnId, metrics }, { type: "turn_failed", provider, turnId, error: "x" },
      ]);
      live.push({ event, timestamp: world.now() });
      world.turn = null;
      world.reply = null;
    }],
    [0.25, async () => {
      const told = await world.rewind();
      if (told) live.push(told);
    }],
    [0.05, async () => {
      await world.start();
      world.turn = null;
    }],
    [9, async () => {
      if (live.length > 0) hear(live.shift());
    }],
    // The connection was away.
    [0.4, async () => { live = live.slice(Math.ceil(random() * live.length)); }],
    [0.1, async () => { isSynced = false; }],
    [2.5, async () => {
      const limit = world.pick([1, 2, 5, 40]);
      const { cursor } = chat;
      const wholeTurns = random() < 0.8;
      const at = (seq) => ({ epoch: cursor.epoch, seq });
      const requests = [{ direction: "tail" }];
      if (cursor) {
        const start = Math.max(1, Math.ceil(random() * cursor.endSeq));
        requests.push(
          { direction: "after", cursor: at(cursor.endSeq) }, { direction: "after", cursor: at(cursor.endSeq) },
          { direction: "before", cursor: at(cursor.startSeq) }, { direction: "before", cursor: at(cursor.startSeq) },
          { direction: "before", cursor: at(start), mergeWindow: true },
          { direction: "after", cursor: at(Math.max(0, cursor.endSeq - 1)) },
        );
      }
      let page = await world.page({ ...world.pick(requests), limit, wholeTurns });
      if (random() < 0.08) page = await asOlderDaemon(page);
      if (random() < 0.6) take(page);
      else pages.push(page);
    }],
    // A page comes in the middle of a thought.
    [0.7, async () => {
      if (!world.turn) world.startTurn();
      for (let count = world.pick([1, 2, 3]); count > 0; count -= 1) {
        live.push(await world.tell({ type: "reasoning", text: world.text() }));
      }
      const lost = random() < 0.4;
      const { cursor } = chat;
      const after = { direction: "after", cursor: cursor && { epoch: cursor.epoch, seq: cursor.endSeq } };
      const early = await world.page(cursor && random() < 0.5 ? after : { direction: "tail" });
      if (random() < 0.5) live.push(await world.tell({ type: "reasoning", text: world.text() }));
      while (!lost && live.length > 0 && random() < 0.9) hear(live.shift());
      take(early);
    }],
    // The chat of a busy agent opens: events come before the page, which knows only some of them.
    [0.4, async () => {
      if (!world.turn) world.startTurn();
      isSynced = false;
      live = [];
      let page = await world.page({ direction: "tail" });
      for (let count = world.pick([2, 4, 8]); count > 0; count -= 1) {
        live.push(await world.tell(world.item()));
        if (random() < 0.3) page = await world.page({ direction: "tail" });
      }
      while (live.length > 0 && random() < 0.95) hear(live.shift());
      take(page);
    }],
    [1, async () => {
      if (pages.length > 0) take(pages.splice(Math.floor(random() * pages.length), 1)[0]);
    }],
  ];
  const all = acts.reduce((sum, [weight]) => sum + weight, 0);
  if (random() < 0.7) take(await world.page({ direction: "tail", limit: 40, wholeTurns: true }));
  for (let step = 0; step < 150; step += 1) {
    let chance = random() * all;
    const [, act] = acts.find(([weight]) => (chance -= weight) < 0) ?? acts[0];
    await act();
  }
  return { seed, steps };
}

const stories = [];
for (let index = 0; index < Number(values.stories); index += 1) {
  stories.push(await story(Number(values.seed) * 100_000 + index));
}
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
const steps = stories.flatMap((one) => one.steps);
const count = (act) => steps.filter((step) => step.act === act).length;
console.log(`${stories.length} stories, ${steps.length} steps, ${count("hear")} events, ${count("take")} pages`);
