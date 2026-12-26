// This is our own test. A terminal worker without terminals ends when its daemon leaves. That is no fault, so the log
// of a daemon that stops has nothing to warn about.
import { expect, onTestFinished, test } from "vitest";
import { createDaemonTestContext } from "../../support/daemon-test-context.ts";

test.skipIf(!process.env.PARITY_DAEMON)("a stop without terminals warns about nothing", { timeout: 60_000 }, async () => {
  const ctx = await createDaemonTestContext();
  onTestFinished(() => ctx.cleanup(), 30_000);
  // Which of the two is faster is up to chance.
  for (let stops = 1; stops <= 5; stops++) {
    await ctx.daemon.restart();
    expect(ctx.daemon.log().match(/Server closed/g)).toHaveLength(stops);
    expect(ctx.daemon.log()).not.toContain("a terminal worker does not answer");
  }
});
