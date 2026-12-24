// From Paseo 0.22.4, packages/server/src/server/agent/providers/claude/project-dir.ts, only what the tests use.
import { realpathSync } from "node:fs";
import { join } from "node:path";

const PROJECT_DIR_LENGTH_CAP = 200;

/** Where Claude Code keeps the conversations of a folder. */
export function claudeProjectDirSync(cwd: string, { configDir }: { configDir: string }): string {
  const canonical = canonicalizeSync(cwd);
  const projectsRoot = join(configDir, "projects");
  return join(projectsRoot, encode(canonical));
}

function canonicalizeSync(input: string): string {
  try {
    return normalizeProjectPath(realpathSync.native(input));
  } catch {
    return normalizeProjectPath(input);
  }
}

function normalizeProjectPath(input: string): string {
  return process.platform === "darwin" ? input.normalize("NFC") : input;
}

function encode(input: string): string {
  const replaced = input.replace(/[^a-zA-Z0-9]/g, "-");
  if (replaced.length <= PROJECT_DIR_LENGTH_CAP) {
    return replaced;
  }
  return `${replaced.slice(0, PROJECT_DIR_LENGTH_CAP)}-${hashSuffix(input)}`;
}

function hashSuffix(input: string): string {
  let hash = 0;
  for (let i = 0; i < input.length; i++) {
    hash = ((hash << 5) - hash + input.charCodeAt(i)) | 0;
  }
  return Math.abs(hash).toString(36);
}
