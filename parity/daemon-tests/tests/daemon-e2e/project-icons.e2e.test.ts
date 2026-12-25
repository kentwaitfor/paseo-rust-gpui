import { afterEach, beforeEach, expect, test } from "vitest";
import { mkdirSync, symlinkSync, writeFileSync } from "node:fs";
import path from "node:path";
import { createDaemonTestContext, type DaemonTestContext } from "../../support/daemon-test-context.ts";

let ctx: DaemonTestContext;

beforeEach(async () => {
  ctx = await createDaemonTestContext();
});

afterEach(() => ctx?.cleanup());

/** The start of a PNG, which is all that the daemon reads. */
function png(width: number, height = width) {
  const bytes = Buffer.alloc(24);
  Buffer.from("89504e470d0a1a0a0000000d49484452", "hex").copy(bytes);
  bytes.writeUInt32BE(width, 16);
  bytes.writeUInt32BE(height, 20);
  return bytes;
}

/** An ICO with one picture in it. */
function ico(picture: Buffer) {
  const head = Buffer.alloc(22);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(1, 4);
  head.writeUInt32LE(picture.length, 14);
  head.writeUInt32LE(head.length, 18);
  return Buffer.concat([head, picture]);
}

function write(name: string, content: Buffer | string) {
  const file = path.join(ctx.daemon.workDir, name);
  mkdirSync(path.dirname(file), { recursive: true });
  writeFileSync(file, content);
}

async function add(name: string) {
  const folder = path.join(ctx.daemon.workDir, name);
  mkdirSync(folder, { recursive: true });
  const { project } = await ctx.client.addProject(folder);
  const { icon } = await ctx.client.getProjectIcon(project!.projectId);
  return { id: project!.projectId, revision: project!.projectIconRevision, icon };
}

const shown = (bytes: Buffer, mimeType = "image/png") => ({ data: bytes.toString("base64"), mimeType });
const upload = (bytes: Buffer) => ({ type: "upload" as const, data: bytes.toString("base64") });

test("a project shows the best picture in its folder", async () => {
  write("p/icon.png", png(1));
  write("p/packages/web/logo.png", png(2));
  write("p/public/src/favicon.png", png(3));
  expect((await add("p")).icon).toEqual(shown(png(2)));
  // Older clients ask by folder.
  expect((await ctx.client.requestProjectIcon(path.join(ctx.daemon.workDir, "p"))).icon).toEqual(shown(png(2)));

  write("q/public/favicon.ico", ico(png(4)));
  write("q/public/icon.png", png(5, 6));
  write("q/public/logo.png", "not a picture");
  const found = await add("q");
  expect(found.icon).toEqual(shown(png(4)));
  expect(found.revision).toMatch(/^automatic:[0-9a-f]{64}$/);

  expect(await add("r")).toMatchObject({ icon: null, revision: "automatic:none:v1" });
});

test("a link does not show a secret of the daemon", async () => {
  const secrets = path.join(ctx.daemon.paseoHome, "terminal-worker");
  mkdirSync(secrets, { recursive: true });
  writeFileSync(path.join(secrets, "secret.svg"), "<svg/>");
  mkdirSync(path.join(ctx.daemon.workDir, "p"));
  symlinkSync(path.join(secrets, "secret.svg"), path.join(ctx.daemon.workDir, "p", "icon.svg"));
  symlinkSync(secrets, path.join(ctx.daemon.workDir, "p", "public"));
  expect((await add("p")).icon).toBeNull();
  await ctx.client.requestProjectIcon(secrets).then(
    (answer) => expect(answer.error).toBe("Access to Paseo daemon state is not allowed"),
    (error) => expect(String(error)).toContain("Access to Paseo daemon state is not allowed"),
  );
});

test("a chosen picture replaces the one in the folder until it is taken away", async () => {
  write("p/icon.png", png(1));
  const { id, revision } = await add("p");
  await ctx.client.setProjectIcon(id, upload(png(7)));
  expect((await add("p")).icon).toEqual(shown(png(7)));
  const { projects } = await ctx.client.listProjects();
  expect(projects[0]).toMatchObject({ projectIconRevision: expect.stringMatching(/^custom:[0-9a-f]{64}$/), projectCustomIconRevision: expect.any(String) });

  await ctx.client.setProjectIcon(id, { type: "automatic" });
  expect(await add("p")).toMatchObject({ icon: shown(png(1)), revision });
});

test.each([
  ["an oblong one", png(8, 9), "Icon must be a square image up to 1024×1024"],
  ["one with too many points", png(1025), "Icon must be a square image up to 1024×1024"],
  ["an SVG", Buffer.from("<svg/>"), "Unsupported or invalid icon file"],
  ["a large file", Buffer.concat([png(8), Buffer.alloc(512 * 1024)]), "Icon must be 512 KB or smaller"],
])("%s cannot be chosen", async (_, bytes, error) => {
  const { id } = await add("p");
  await expect(ctx.client.setProjectIcon(id, upload(bytes))).rejects.toThrow(error);
  expect((await add("p")).icon).toBeNull();
});
