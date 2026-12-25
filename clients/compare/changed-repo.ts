import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import path from "node:path";

/** A branch with a commit of its own, and with changes that are in no commit yet. */
export function change(repo: string) {
  const author = ["-c", "user.name=A", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"];
  const git = (...words: string[]) => execFileSync("git", [...author, ...words], { cwd: repo, stdio: "pipe" });
  const write = (name: string, lines: string[]) => {
    mkdirSync(path.dirname(path.join(repo, name)), { recursive: true });
    writeFileSync(path.join(repo, name), `${lines.join("\n")}\n`);
  };
  const numbered = (count: number, text: string) => Array.from({ length: count }, (_, at) => `${text} ${at + 1};`);
  const before = numbered(30, "const line =");
  const value = numbered(12, "let value =");
  write("src/app/main.ts", before);
  write("src/app/old.css", numbered(4, "a"));
  write("src/lib/deep/inner/value.rs", value);
  write("README.md", ["# Hello", "", "Text"]);
  write("Makefile", ["all:"]);
  git("add", "-A");
  git("commit", "-m", "Start");
  git("checkout", "-b", "feature");
  write("src/lib/deep/inner/value.rs", [...value, "let last = 1;"]);
  write("config.yaml", ["a: 1"]);
  git("add", "-A");
  git("commit", "-m", "Add the last value");
  git("commit", "--allow-empty", "-m", "Say in a line that is too long for the sidebar what this commit is for");
  git("commit", "--allow-empty", "-m", "Try again");
  write("src/app/main.ts", [...before.slice(0, 3), "const other = 1;", ...before.slice(3, 20), ...before.slice(21)]);
  rmSync(path.join(repo, "src/app/old.css"));
  const long = "src/app/a-component-with-a-name-that-is-much-too-long-for-the-tree.tsx";
  write(long, numbered(120, "export const x ="));
  write("README.md", ["# Hello", "", "Other text"]);
  write("Makefile", ["all: one"]);
}
