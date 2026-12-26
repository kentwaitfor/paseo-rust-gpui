// From Paseo 0.22.4, packages/server/src/server/agent/model-catalog.e2e.test.ts. Only the setup was changed.
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

describe("provider model catalogs (e2e)", { timeout: 60_000 }, () => {
  let ctx: DaemonTestContext;

  beforeEach(async () => {
    ctx = await createDaemonTestContext({ claude: true, opencode: true });
  });

  afterEach(() => ctx.cleanup());

  test("Claude catalog exposes Sonnet and Haiku variants", async () => {
    const result = await ctx.client.listProviderModels("claude");

    expect(result.error).toBeNull();
    const texts = (result.models ?? []).map(({ id, label, description }) =>
      [id, label, description].join(" ").toLowerCase(),
    );
    expect(texts.some((text) => text.includes("sonnet"))).toBe(true);
    expect(texts.some((text) => text.includes("haiku"))).toBe(true);
  });

  test.each([
    ["Codex catalog exposes normalized models", "codex"],
    ["OpenCode catalog returns models from multiple providers", "opencode"],
  ])("%s", async (_name, provider) => {
    const result = await ctx.client.listProviderModels(provider);

    expect(result.error).toBeNull();
    expect(result.models).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          provider,
          id: expect.any(String),
          label: expect.any(String),
        }),
      ]),
    );
  });
});
