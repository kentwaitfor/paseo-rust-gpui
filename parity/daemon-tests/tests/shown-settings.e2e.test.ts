// Clients offer only what the settings say the daemon does.
import { expect, test } from "vitest";
import { createDaemonTestContext } from "../support/daemon-test-context.ts";

test("clients see and change whether agents get tools for schedules, and whether merged work is archived", async () => {
  const ctx = await createDaemonTestContext();
  try {
    const seen = async () => {
      const { config } = await ctx.client.getDaemonConfig();
      return { schedules: config.tools?.groups?.schedules, archives: config.autoArchiveAfterMerge };
    };
    expect(await seen()).toEqual({ schedules: true, archives: false });
    await ctx.client.patchDaemonConfig({ autoArchiveAfterMerge: true, tools: { groups: { schedules: false } } });
    expect(await seen()).toEqual({ schedules: false, archives: true });
  } finally {
    await ctx.cleanup();
  }
});
