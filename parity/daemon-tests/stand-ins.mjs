// Lets a test use the real `claude` and `codex` programs with a scripted model, see model-server.mjs.
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";

/**
 * Starts the scripted model. `requestLog` gets each request as one line of JSON. With `paseoReplies` it answers
 * like Paseo's own fake provider.
 * @param {{ requestLog?: string, paseoReplies?: boolean }} [options]
 */
export async function startModel({ requestLog, paseoReplies = false } = {}) {
  const args = [...(paseoReplies ? ["--paseo"] : []), ...(requestLog ? [requestLog] : [])];
  const server = spawn(process.execPath, [path.join(import.meta.dirname, "model-server.mjs"), ...args], {
    stdio: ["pipe", "pipe", "inherit"],
  });
  const [port] = await once(server.stdout, "data");
  return {
    url: `http://127.0.0.1:${String(port).trim()}`,
    async stop() {
      const ended = once(server, "exit");
      server.stdin.end();
      await ended;
    },
  };
}

/** The environment in which a daemon's `claude` talks to the model. `folder` is its settings folder. */
export function claudeEnv(model, folder) {
  mkdirSync(folder, { recursive: true });
  return {
    CLAUDE_CONFIG_DIR: folder,
    ANTHROPIC_BASE_URL: model.url,
    ANTHROPIC_API_KEY: "stand-in",
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: "1",
  };
}

/** The environment in which a daemon's `codex` talks to the model. `folder` is its settings folder. */
export function codexEnv(model, folder) {
  mkdirSync(folder, { recursive: true });
  const settings = [
    'model = "stand-in"',
    'model_provider = "stand-in"',
    "[model_providers.stand-in]",
    'name = "Stand-in"',
    `base_url = "${model.url}/v1"`,
    'wire_api = "responses"',
  ];
  writeFileSync(path.join(folder, "config.toml"), `${settings.join("\n")}\n`);
  return { CODEX_HOME: folder };
}
