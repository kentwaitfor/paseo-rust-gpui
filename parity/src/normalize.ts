import { type Frame, innerMessage, isObject, type Json } from "./frames.ts";
import type { Recording } from "./record.ts";
import { MASK_RULES, type MaskRule } from "./rules.ts";
import { shortenTextNumbers } from "./sequence.ts";

/**
 * A recording with run-specific values masked and its messages split into channels.
 *
 * Order inside a channel is strict. Order between channels is not compared, because the original
 * itself delivers them in varying order: agent updates race with replies to requests, and replies
 * race with each other.
 */
export interface Normalized {
  channels: Record<string, Json[]>;
  state: Json;
}

interface Entry {
  channel: string;
  body: Record<string, unknown>;
}

export function normalize(recording: Recording): Normalized {
  const frames = maskPlaces(recording.frames, recording.places);
  const entries = joinPieces(frames.map(toEntry));
  shortenTextNumbers(entries.map(({ body }) => body));
  const mask = createMasker();
  const channels = new Map<string, Json[]>();
  // Channels are numbered in the order the client caused them, never by arrival, so that a harmless
  // race cannot change the numbers. Client messages come first and name most IDs.
  for (const { channel, body } of inStableOrder(entries)) {
    const name = mask(channel, "requestId") as string;
    channels.set(name, [...(channels.get(name) ?? []), mask(body, "")]);
  }
  const state = mask(maskPlaces(recording.state, recording.places), "") as Record<string, Json>;
  return {
    channels: Object.fromEntries(channels),
    state: { ...state, paseoHome: [...(state.paseoHome as string[])].sort() },
  };
}

function maskPlaces<T>(value: T, places: Record<string, string>): T {
  let text = JSON.stringify(value);
  for (const [place, name] of Object.entries(places).sort(([a], [b]) => b.length - a.length)) {
    text = text.replaceAll(JSON.stringify(place).slice(1, -1), name);
  }
  return JSON.parse(text);
}

function toEntry(frame: Frame): Entry {
  const at = `connection ${frame.conn}`;
  if (frame.kind === "binary") return terminalEntry(frame, at);
  if (frame.kind !== "text") {
    const body = { [frame.kind]: frame.data, by: frame.dir, on: at };
    return { channel: frame.dir === "client" ? "client" : at, body };
  }
  if (frame.dir === "client") return { channel: "client", body: { on: at, text: frame.data } };
  const body = { text: frame.data };
  const message = innerMessage(frame.data);
  const payload = isObject(message?.payload) ? message.payload : {};
  if (typeof payload.requestId === "string") return { channel: `reply ${payload.requestId}`, body };
  const agentId = payload.agentId ?? (isObject(payload.agent) ? payload.agent.id : undefined);
  if (typeof agentId === "string") return { channel: `${at} agent ${agentId}`, body };
  if (typeof payload.idempotencyKey === "string") {
    return { channel: `${at} creation ${payload.idempotencyKey}`, body };
  }
  return { channel: at, body };
}

const TERMINAL_OUTPUT = 0x01;
const TERMINAL_RESTORE_START = 0x06;
const TERMINAL_RESTORE_CHUNK = 0x07;

/** Binary frames are one byte of kind, one byte of terminal slot, then the content. */
function terminalEntry(frame: Frame, at: string): Entry {
  const bytes = Buffer.from(frame.data as string, "base64");
  const kind = bytes[0];
  const content = bytes.subarray(2);
  const channel = frame.dir === "client" ? "client" : `${at} terminal slot ${bytes[1]}`;
  // Latin-1 keeps every byte, even when a character is split over two frames.
  if (kind === TERMINAL_OUTPUT) return { channel, body: { output: content.toString("latin1") } };
  if (kind === TERMINAL_RESTORE_CHUNK) {
    return { channel, body: { restore: content.toString("latin1") } };
  }
  if (kind === TERMINAL_RESTORE_START) {
    return { channel, body: { restoreStart: JSON.parse(content.toString("utf8")) } };
  }
  return { channel, body: { kind, content: content.toString("latin1") } };
}

/** Joins text and terminal output that arrived in pieces: where it was cut depends on timing. */
function joinPieces(entries: Entry[]): Entry[] {
  const joined: Entry[] = [];
  const last = new Map<string, Entry>();
  for (const entry of entries) {
    const previous = last.get(entry.channel);
    if (previous && append(previous.body, entry.body)) continue;
    const copy = structuredClone(entry);
    joined.push(copy);
    last.set(entry.channel, copy);
  }
  return joined;
}

function append(target: Record<string, unknown>, next: Record<string, unknown>): boolean {
  for (const key of ["output", "restore"]) {
    if (typeof target[key] === "string" && typeof next[key] === "string") {
      target[key] += next[key];
      return true;
    }
  }
  const [a, b] = [streamedText(target), streamedText(next)];
  if (!a || !b || a.owner !== b.owner) return false;
  // Pieces carry consecutive numbers. A gap means one was lost, so it must stay visible.
  const { lastSeq = a.payload.seq } = a.payload;
  if (typeof b.payload.seq === "number" && b.payload.seq !== Number(lastSeq) + 1) return false;
  a.item.text = `${a.item.text}${b.item.text}`;
  a.payload.lastSeq = b.payload.seq;
  return true;
}

function streamedText(body: Record<string, unknown>) {
  const message = innerMessage(body.text);
  if (message?.type !== "agent_stream" || !isObject(message.payload)) return null;
  const { payload } = message;
  const event = isObject(payload.event) ? payload.event : {};
  const item = isObject(event.item) ? event.item : {};
  if (item.type !== "assistant_message" && item.type !== "reasoning") return null;
  if (typeof item.text !== "string") return null;
  // Everything but the text, time and number has to match for two pieces to be one text.
  const owner = JSON.stringify([
    { ...payload, event: null, timestamp: null, seq: null, lastSeq: null },
    { ...event, item: null },
    { ...item, text: null },
  ]);
  return { payload, item, owner };
}

function inStableOrder(entries: Entry[]): Entry[] {
  const groups = new Map<string, Entry[]>([["client", []]]);
  for (const entry of entries) {
    const group = groups.get(entry.channel);
    if (group) group.push(entry);
    else groups.set(entry.channel, [entry]);
  }
  const client = JSON.stringify(groups.get("client"));
  const rank = ([channel]: [string, Entry[]]): number => {
    if (channel === "client") return -1;
    if (!channel.startsWith("reply ")) return Number.MAX_SAFE_INTEGER;
    const asked = client.indexOf(channel.slice("reply ".length));
    return asked === -1 ? Number.MAX_SAFE_INTEGER - 1 : asked;
  };
  return [...groups].sort((a, b) => rank(a) - rank(b)).flatMap(([, group]) => group);
}

function createMasker(): (value: unknown, field: string) => Json {
  const seen = new Map<string, string>();
  const number = (rule: MaskRule, text: string): string => {
    if (rule.as === "constant") return `<${rule.name}>`;
    const known = seen.get(text);
    if (known) return known;
    const name = `<id ${seen.size + 1}>`;
    seen.set(text, name);
    return name;
  };
  const mask = (value: unknown, field: string): Json => {
    if (Array.isArray(value)) return value.map((item) => mask(item, `${field}[]`));
    if (isObject(value)) {
      return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, mask(item, key)]));
    }
    if (typeof value !== "string") return value as Json;
    return MASK_RULES.filter((rule) => rule.fields.includes(field)).reduce(
      (text, rule) => text.replace(rule.pattern, (match) => number(rule, match)),
      value,
    );
  };
  return mask;
}
