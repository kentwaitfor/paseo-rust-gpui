import { defineConfig } from "vitest/config";

// The time limits are those of Paseo's own configuration. Each test has a daemon of its own, so files can run
// side by side.
export default defineConfig({
  test: {
    include: ["tests/**/*.e2e.test.ts"],
    testTimeout: 30_000,
    hookTimeout: 60_000,
    setupFiles: ["support/own-environment.ts"],
    pool: "forks",
    maxWorkers: 3,
    // The Git of the tests themselves reaches no other machine either.
    env: { GIT_ALLOW_PROTOCOL: "file" },
  },
});
