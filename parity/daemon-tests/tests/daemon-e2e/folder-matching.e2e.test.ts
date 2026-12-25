import { afterEach, beforeEach, expect, test } from "vitest";
import { mkdirSync, symlinkSync } from "node:fs";
import path from "node:path";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(() => ctx?.cleanup());

async function open(folder: string) {
  const { workspace } = await ctx.client.openProject(folder);
  expect(workspace).toMatchObject({ workspaceDirectory: folder, projectRootPath: folder });
  return { workspace: workspace!.id, project: workspace!.projectId };
}

async function create(folder: string, projectId?: string | null) {
  const { workspace } = await ctx.client.createWorkspace({ source: { kind: "directory", path: folder, projectId: projectId ?? undefined } });
  return { workspace: workspace!.id, project: workspace!.projectId };
}

test.each(["the link", "the folder"])("a folder and a link to it are two projects, %s first", async (first) => {
  const folder = path.join(ctx.daemon.workDir, "folder");
  const link = path.join(ctx.daemon.workDir, "link");
  mkdirSync(folder);
  symlinkSync(folder, link);
  const [one, other] = first === "the link" ? [link, folder] : [folder, link];

  const opened = await open(one);
  const second = await open(other);
  expect(second.workspace).not.toBe(opened.workspace);
  expect(second.project).not.toBe(opened.project);
  expect(await open(one)).toEqual(opened);
  expect(await open(other)).toEqual(second);
  expect((await create(other)).project).toBe(second.project);
});

test("a new workspace without a chosen project gets the one of exactly its folder", async () => {
  const folder = path.join(ctx.daemon.workDir, "folder");
  const below = path.join(folder, "below");
  mkdirSync(below, { recursive: true });
  const { project } = await open(folder);
  expect((await create(below, project)).project).toBe(project);

  const own = await create(below);
  expect(own.project).not.toBe(project);
  expect((await create(below)).project).toBe(own.project);
});
