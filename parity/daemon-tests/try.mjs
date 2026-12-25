// Has a short conversation with `claude` or `codex` through a daemon, with the scripted model.
// Usage: node try.mjs claude|codex <program> [daemon]. Without a daemon it uses the original one.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { originalDaemon } from "../src/daemon.ts";
import { withoutProviders } from "../src/programs.ts";
import { World } from "../src/world.ts";
import { claudeEnv, codexEnv, startModel } from "./stand-ins.mjs";

const [provider, program, daemon] = process.argv.slice(2);
if (!["claude", "codex"].includes(provider) || !program) {
  console.error("usage: node try.mjs claude|codex <program> [daemon]");
  process.exit(2);
}
const folder = realpathSync(mkdtempSync(path.join(tmpdir(), "stand-ins-")));
mkdirSync(path.join(folder, "bin"));
symlinkSync(path.resolve(program), path.join(folder, "bin", provider));
const model = await startModel();
const settings = path.join(folder, "settings");
const world = await World.create(
  daemon ? { name: "port", command: path.resolve(daemon), args: [], cwd: folder } : originalDaemon(),
  `stand-ins-${process.pid}`,
  {
    PATH: [path.join(folder, "bin"), withoutProviders(`${path.dirname(process.execPath)}:/usr/bin:/bin`)].join(":"),
    ...(provider === "claude" ? claudeEnv(model, settings) : codexEnv(model, settings)),
  },
);
try {
  const client = await world.connect();
  const { workspace } = await client.openProject(world.repo);
  const agent = await client.createAgent({ provider, cwd: world.repo, workspaceId: workspace.id });
  for (const text of ["Hello", "RUN echo one", "What did I say?"]) {
    await client.sendMessage(agent.id, text);
    const { status, error } = await client.waitForFinish(agent.id, 60_000);
    console.log(text, "->", status, error ?? "");
    if (status === "permission") {
      const { agent: asking } = await client.fetchAgent(agent.id);
      for (const { id } of asking.pendingPermissions) await client.respondToPermission(agent.id, id, { behavior: "allow" });
      console.log("  allowed ->", (await client.waitForFinish(agent.id, 60_000)).status);
    }
  }
  const { entries } = await client.fetchAgentTimeline(agent.id, {});
  for (const { item } of entries) console.log(`  ${item.type}: ${item.text ?? item.name ?? ""}`);
} finally {
  await world.dispose();
  rmSync(world.root, { recursive: true, force: true });
  await model.stop();
  rmSync(folder, { recursive: true, force: true });
}
