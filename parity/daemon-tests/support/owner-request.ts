// From Paseo 0.22.4, packages/server/src/server/test-utils/owner-request.ts.
// Changed: a file that is only half there is read again.
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { Agent } from "undici";

/** Requests over the daemon's private socket count as the owner's. */
export function ownerRequest(endpoint: string): RequestInit {
  const dispatcher = new Agent({ connect: { socketPath: endpoint } });
  return { dispatcher } as unknown as RequestInit;
}

/** A daemon writes this down a moment after it starts to answer. Paseo empties the file for that and writes it again. */
export async function readOwnerEndpointFromHome(paseoHome: string): Promise<string> {
  const deadline = Date.now() + 5_000;
  while (true) {
    const file = await readFile(join(paseoHome, "paseo.pid"), "utf8").catch(() => "{}");
    const ownerEndpoint = ownerEndpointIn(file);
    if (ownerEndpoint) return ownerEndpoint;
    if (Date.now() > deadline) throw new Error("The daemon did not say where its private socket is");
    await delay(20);
  }
}

function ownerEndpointIn(file: string): string | null | undefined {
  try {
    return (JSON.parse(file) as { ownerEndpoint?: string | null }).ownerEndpoint;
  } catch {
    return undefined;
  }
}
