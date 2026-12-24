import { innerMessage, isObject } from "./frames.ts";

/**
 * The daemon numbers timeline items, and gives streamed text one number per 60 ms batch. How many
 * numbers a text uses therefore depends on timing. This counts every text as two numbers, its first
 * and its last, and moves the later numbers down to match. Gaps between items stay visible.
 */
export function shortenTextNumbers(bodies: Record<string, unknown>[]): void {
  const timelines = bodies.flatMap((body) => {
    const payload = innerMessage(body.text)?.payload;
    return isObject(payload) && typeof payload.epoch === "string" ? [{ payload, epoch: payload.epoch }] : [];
  });
  const texts = new Map<string, Array<[number, number]>>();
  for (const { payload, epoch } of timelines) {
    const spans = texts.get(epoch) ?? [];
    texts.set(epoch, spans);
    if (typeof payload.lastSeq === "number") spans.push([Number(payload.seq), payload.lastSeq]);
    for (const entry of Array.isArray(payload.entries) ? payload.entries : []) {
      if (entry.item?.type !== "assistant_message" && entry.item?.type !== "reasoning") continue;
      if (Array.isArray(entry.collapsed) && entry.collapsed.length > 0) {
        spans.push([entry.seqStart, entry.seqEnd]);
      }
    }
  }
  for (const { payload, epoch } of timelines) {
    renumber(payload, mergeOverlaps(texts.get(epoch) ?? []));
  }
}

const NUMBER_FIELDS = new Set([
  "seq",
  "lastSeq",
  "seqStart",
  "seqEnd",
  "startSeq",
  "endSeq",
  "minSeq",
  "maxSeq",
  "nextSeq",
]);

function renumber(value: unknown, texts: Array<[number, number]>): void {
  if (Array.isArray(value)) for (const item of value) renumber(item, texts);
  if (!isObject(value)) return;
  for (const [key, item] of Object.entries(value)) {
    if (typeof item === "number" && NUMBER_FIELDS.has(key)) value[key] = shorten(item, texts);
    else renumber(item, texts);
  }
}

function shorten(seq: number, texts: Array<[number, number]>): number {
  const removed = texts
    .filter(([first]) => seq > first)
    .reduce((sum, [first, last]) => sum + Math.min(seq, last) - first - 1, 0);
  return seq - removed;
}

function mergeOverlaps(spans: Array<[number, number]>): Array<[number, number]> {
  const merged: Array<[number, number]> = [];
  for (const [first, last] of spans.filter(([a, b]) => b > a).sort((a, b) => a[0] - b[0])) {
    const previous = merged.at(-1);
    if (previous && first <= previous[1]) previous[1] = Math.max(previous[1], last);
    else merged.push([first, last]);
  }
  return merged;
}
