import { expect, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";

test("there is no pairing link while the relay is off", async () => {
  const ctx = await createDaemonTestContext();
  try {
    const { requestId: _, ...offer } = await ctx.client.getDaemonPairingOffer();
    expect(offer).toEqual({ url: "", qr: null, relayEnabled: false });
  } finally {
    await ctx.cleanup();
  }
});
