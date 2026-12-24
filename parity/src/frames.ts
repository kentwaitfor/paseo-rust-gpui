/** One thing that crossed the wire between a client and the daemon. */
export interface Frame {
  /** Milliseconds since the recording began. Never compared. */
  ms: number;
  /** Which client connection, counted from 1. */
  conn: number;
  kind: "open" | "close" | "text" | "binary";
  dir: "client" | "daemon";
  /** Parsed JSON for text, base64 for binary, close code and reason for close. */
  data: unknown;
}

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

export function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** The session message inside its envelope, or the envelope itself for hello, ping and pong. */
export function innerMessage(data: unknown): Record<string, unknown> | null {
  if (!isObject(data)) return null;
  return data.type === "session" && isObject(data.message) ? data.message : data;
}
