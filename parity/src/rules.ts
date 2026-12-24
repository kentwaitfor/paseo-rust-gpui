/**
 * The only values the checker may hide. Every rule names its fields and says why they vary.
 *
 * A rule hides just the part of the value its pattern matches, so a field that changes shape, or an
 * unlisted field that starts to vary, still shows up as a difference. `id` rules replace each value
 * with a number in order of first use, so the same ID must still appear in the same places.
 */
export interface MaskRule {
  fields: string[];
  pattern: RegExp;
  as: "id" | "constant";
  name: string;
  reason: string;
}

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/g;
const ISO_TIME = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/g;

export const MASK_RULES: MaskRule[] = [
  {
    name: "message-id",
    fields: ["requestId", "subscriptionId", "idempotencyKey", "messageId", "clientMessageId"],
    pattern: UUID,
    as: "id",
    reason: "The client or daemon makes a new random ID for every request, subscription and message.",
  },
  {
    name: "entity-id",
    fields: [
      "id",
      "agentId",
      "agentIds[]",
      "sessionId",
      "turnId",
      "terminalId",
      "epoch",
      "callId",
      "usageScopeKey",
    ],
    pattern: UUID,
    as: "id",
    reason: "The daemon makes a new random ID for every agent, session, turn, terminal and timeline.",
  },
  {
    name: "workspace-id",
    fields: ["id", "workspaceId"],
    pattern: /wks_[0-9a-f]{16}/g,
    as: "id",
    reason: "The daemon makes a new random ID for every workspace.",
  },
  {
    name: "project-id",
    fields: ["projectId", "projectKey"],
    pattern: /prj_[0-9a-f]{16}/g,
    as: "id",
    reason: "The daemon makes a new random ID for every project.",
  },
  {
    name: "time",
    fields: [
      "createdAt",
      "updatedAt",
      "archivedAt",
      "startedAt",
      "timestamp",
      "lastUserMessageAt",
      "attentionTimestamp",
      "statusEnteredAt",
    ],
    pattern: ISO_TIME,
    as: "constant",
    reason: "Clock readings. The format is checked, the time itself is not.",
  },
  {
    name: "worktree-folder",
    fields: ["workspaceDirectory", "worktreePath"],
    pattern: /(?<=\/worktrees\/)[0-9a-z]{8}(?=\/)/g,
    as: "id",
    reason: "A hash of the repository path, which is a different temporary folder in every run.",
  },
  {
    name: "host-name",
    fields: ["hostname"],
    pattern: /^.+$/g,
    as: "constant",
    reason: "The name of the machine the daemon runs on.",
  },
  {
    name: "saved-file-name",
    fields: ["paseoHome[]"],
    pattern: new RegExp(`(?<=^agents/[^/]+/)${UUID.source}(?=\\.json$)`, "g"),
    as: "id",
    reason: "Agent files are named after the agent's random ID.",
  },
  {
    name: "saved-file-hash",
    fields: ["paseoHome[]"],
    pattern: /(?<=^(?:creations|agent-requests)\/)[0-9a-f]{64}(?=\.(?:json|claim)$)/g,
    as: "constant",
    reason: "Receipt files are named after a hash of a random request ID.",
  },
];
