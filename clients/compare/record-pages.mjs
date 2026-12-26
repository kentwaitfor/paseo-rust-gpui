// Asks the original app for the page of random branches and files on the website of their host. The Rust client has to
// open the same: see paseo-references/tests/pages.rs.
//
//   node record-pages.mjs <Paseo's source, at the version of the port> <file> [--stories 400] [--seed 1]

import { writeFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { buildApp, partly } from "./original-app.mjs";
import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "400" }, seed: { type: "string", default: "1" } },
});
const [source, file] = positionals;
const app = await buildApp(source, `
  export { planWorkspaceOpenTargets } from "@/workspace/open-in-editor/planner";
`, {
  "react-native": partly(`Platform: { OS: "web", select: ({ web }) => web }`),
});

const FORGES = ["github", "gitlab", "gitea", "forgejo", "codeberg"];

function story(seed) {
  const random = randomFrom(seed);
  const chance = (often) => random() < often;
  const pick = (list) => list[Math.floor(random() * list.length)];

  const host = pick([
    "github.com", "GitHub.com", "ssh.github.com", "gitlab.com", "gitlab.com.", "gitea.com", "codeberg.org",
    "git.example.com", "git.example.com", "work", "[::1]", "a_b.example", "-wrong",
  ]);
  const path = pick(["me/app", "me/app", "group/inner/app", "app", "me//app", "me/a%20b", "me/a b", "me/../app", "%zz", ""]);
  const end = pick([".git", ".git", "", "/", ".git/"]);
  const port = chance(0.4) ? pick([":22", ":80", ":443", ":3000", ":60443"]) : "";
  const remoteUrl = chance(0.05) ? pick([null, "", "../app", "/home/me/app", "file:///me/app", "git://github.com/me/app"]) : pick([
    `git@${host}:${path}${end}`, `ssh://git@${host}${port}/${path}${end}`,
    `https://${host}${port}/${path}${end}`, `https://me:word!@${host}${port}/${path}${end}`, `http://${host}${port}/${path}${end}`,
  ]);

  const [slash, start] = pick([["/", "/work"], ["/", "/work"], ["/", "/work"], ["\\", "C:\\Work"], ["/", "c:/work"], ["/", "//server/work"]]);
  const at = (...parts) => [start, ...parts].join(slash);
  const inner = pick(["", "", "client", "client/web", "../other"]);
  const workspace = inner ? at("app", ...inner.split("/")) : at("app") + pick(["", "", slash]);
  const inside = pick(["src/main.rs", "a b/ä#?.rs", "./src/../x.rs", "it's (1)!*~.md", "&=+$,;:@.txt", "src\\main.rs", "/", "../../../x.rs", "../README.md"]);
  const location = {
    path: pick([
      ...Array(8).fill(inside), `${workspace}${slash}${inside}`, at("app", "README.md"), at("App", "README.md"), at("application", "x"),
      workspace, "~/x.rs", "/etc/hosts", "D:\\Temp\\x",
    ]),
    ...(chance(0.8) ? { lineStart: pick([1, 7]) } : {}), ...(chance(0.6) ? { lineEnd: pick([1, 7, 9]) } : {}),
  };
  const told = pick(["right", "right", "right", "null", "none", "none", "odd"]);
  const status = {
    isGit: chance(0.97),
    repoRoot: pick([at("app"), at("app"), at("app"), `${at("app")}${slash}`, "/link/app", ""]),
    ...(told === "none" ? {} : { worktreeRelativeCwd: { right: inner, null: null, odd: `/${inner}/./` }[told] }),
    remoteUrl,
    ...(chance(0.3) ? { forgeWeb: { host: pick(["github.com", "git.example.com", "web.example"]), ...(chance(0.3) ? { referenceRepository: "they/app" } : {}) } } : {}),
    currentBranch: pick(["main", "main", "main", "feature/a b", "fix#1%ä", " main ", "HEAD", "", null]),
  };
  const forge = chance(0.5) ? pick([...FORGES, ...FORGES, "other", ""]) : null;
  const active = chance(0.75) ? location : null;
  const [is] = app.planWorkspaceOpenTargets({
    workspaceDirectory: workspace, activeFile: active, desktopTargets: [], canUseDesktopBridge: false, isLocalExecution: false,
    checkoutStatus: status, forge,
  });
  return { workspace, status, forge, file: active, is: is ? { forge: is.forge, url: is.url } : null };
}

const stories = [];
for (let index = 0; index < Number(values.stories); index += 1) stories.push(story(Number(values.seed) * 100_000 + index));
writeFileSync(file, stories.map((one) => `${JSON.stringify(one)}\n`).join(""));
console.log(`${stories.length} stories, ${stories.filter(({ is }) => is).length} with a page, ${stories.filter(({ is }) => is?.url.includes("#L")).length} with a line`);
