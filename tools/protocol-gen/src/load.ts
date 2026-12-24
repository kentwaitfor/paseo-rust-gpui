// Loads the published schemas and reads them into nodes.

import { readdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import * as messages from "@getpaseo/protocol/messages";
import * as browser from "@getpaseo/protocol/browser-automation/rpc-schemas";
import type { z } from "zod";
import { IrBuilder, type Node } from "./ir.ts";
import type { NamedIr } from "./rust.ts";

/** What a connection can carry: both envelopes, and the replies to a tunnel's first message. */
export const ROOTS = {
  ClientFrame: messages.WSInboundMessageSchema,
  DaemonFrame: messages.WSOutboundMessageSchema,
  TunnelReply: messages.WSTunnelHandshakeResponseSchema,
};

/**
 * Fields the 0.22.4 daemon sends that its schemas leave out, by exported schema. Paseo's clients
 * drop them, but a daemon that did not send them would differ on the wire. They were found by the
 * crate's test on recorded messages, which fails when a field is lost.
 */
const UNDECLARED = [
  { name: "AgentMode", in: "AgentSnapshotPayload", field: "availableModes", keys: ["permissionTier"] },
];

export async function buildIr(): Promise<NamedIr> {
  const builder = new IrBuilder({
    attachment: messages.AgentAttachmentSchema,
    browserCommands: [...browser.BROWSER_AUTOMATION_COMMAND_NAMES],
  });
  const roots = Object.fromEntries(
    Object.entries(ROOTS).map(([name, schema]) => [name, builder.add(schema, name)]),
  );
  const exported = await exportedNames();
  const names = new Map<number, string>();
  builder.schemas.forEach((schema, id) => {
    const name = exported.get(schema);
    if (name) names.set(id, name);
  });
  for (const [name, id] of Object.entries(roots)) names.set(id, name);
  const any = builder.nodes.findIndex((node) => node.t === "any");
  for (const { name, in: owner, field, keys } of UNDECLARED) {
    const parent = [...names].find(([, known]) => known === owner);
    let id = parent && fieldOf(builder.nodes[parent[0]], field);
    while (id !== undefined && builder.nodes[id].t !== "obj") id = insideOf(builder.nodes[id]);
    const node = id === undefined ? undefined : builder.nodes[id];
    if (id === undefined || node?.t !== "obj") throw new Error(`No object at ${owner}.${field}`);
    for (const key of keys) node.fields.push({ key, node: any, optional: true, undeclared: true });
    names.set(id, name);
  }
  return { nodes: builder.nodes, roots, names };
}

/** Every schema the package exports, by its name without the "Schema" ending. */
async function exportedNames(): Promise<Map<z.core.$ZodType, string>> {
  const names = new Map<z.core.$ZodType, string>();
  const root = new URL("./", import.meta.resolve("@getpaseo/protocol/messages"));
  const files = readdirSync(fileURLToPath(root), { recursive: true, encoding: "utf8" })
    .filter((file) => file.endsWith(".js"))
    // messages.js first, because its names are the ones the documentation uses.
    .sort((a, b) => Number(b === "messages.js") - Number(a === "messages.js") || (a < b ? -1 : 1));
  for (const file of files) {
    const module = (await import(new URL(file, root).href)) as Record<string, unknown>;
    for (const [key, value] of Object.entries(module)) {
      if (!key.endsWith("Schema") || !isSchema(value) || names.has(value)) continue;
      names.set(value, key.slice(0, -"Schema".length));
    }
  }
  return names;
}

function isSchema(value: unknown): value is z.core.$ZodType {
  return typeof value === "object" && value !== null && "_zod" in value;
}

function fieldOf(node: Node, key: string): number | undefined {
  return node.t === "obj" ? node.fields.find((field) => field.key === key)?.node : undefined;
}

function insideOf(node: Node): number | undefined {
  if (node.t === "arr") return node.item;
  return node.t === "opt" || node.t === "nullable" ? node.inner : undefined;
}
