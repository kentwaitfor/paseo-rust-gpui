import { defineConfig } from "vitest/config";

// The limits are those of Paseo's own configuration. One file at a time, as there.
export default defineConfig({
  test: {
    include: ["tests/**/*.e2e.test.ts"],
    testTimeout: 30_000,
    hookTimeout: 60_000,
    pool: "forks",
    fileParallelism: false,
  },
});
