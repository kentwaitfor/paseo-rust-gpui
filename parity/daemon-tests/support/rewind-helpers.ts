// From Paseo 0.22.4, packages/server/src/server/daemon-e2e/test-utils/rewind-helpers.ts. Only what the tests here use.
import { access } from "node:fs/promises";
import type { DaemonClient } from "./daemon-client.ts";

export type TimelineItem = Awaited<ReturnType<DaemonClient["fetchAgentTimeline"]>>["entries"][number]["item"];

export function userMessageIdForToken(items: TimelineItem[], token: string): string {
  const item = items.find((candidate) => candidate.type === "user_message" && candidate.text.includes(token));
  if (item?.type !== "user_message" || !item.messageId) {
    throw new Error(`Timeline did not contain a user message id for ${token}`);
  }
  return item.messageId;
}

export async function fetchTimelineItems(client: DaemonClient, agentId: string): Promise<TimelineItem[]> {
  const timeline = await client.fetchAgentTimeline(agentId, {
    direction: "tail",
    limit: 0,
    projection: "canonical",
  });
  return timeline.entries.map((entry) => entry.item);
}

export function textsOf(items: TimelineItem[], role: "user_message" | "assistant_message"): string[] {
  return items.flatMap((item) => (item.type === role ? [item.text] : []));
}

export async function fileExists(filePath: string): Promise<boolean> {
  try {
    await access(filePath);
    return true;
  } catch {
    return false;
  }
}
