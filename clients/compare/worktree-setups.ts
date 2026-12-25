// Setups of a worktree that nobody ran, as a daemon would tell of them.

const command = (index: number, text: string, status: string, log = "", durationMs?: number) =>
  ({ index, command: text, cwd: "/work/app", log, status, exitCode: status === "running" ? null : 0, durationMs });
const setup = (status: string, commands: object[] = [], more = {}) =>
  ({ status, detail: { type: "worktree_setup", worktreePath: "/work/app", branchName: "feature", log: "", commands }, error: null, ...more });

const install = "added 812 packages in 14s\n\n143 packages are looking for funding\n  run `npm fund` for details\n";
const long = `compiling a-crate-with-a-long-name ${"and-another-one ".repeat(12)}\n0%\r40%\r100%\n${"x".repeat(180)}\n`;
const lines = Array.from({ length: 60 }, (_, at) => `line ${at + 1} of the build`).join("\n");

export const setups: Record<string, object | null> = {
  waiting: null,
  nothing: setup("completed"),
  running: setup("running", [
    command(1, "npm ci", "completed", install, 14_210),
    command(2, "cargo build --workspace --all-targets --features a-long-list,of-features,that-has,no-room-here,at-all,really-none", "running", long),
  ]),
  quiet: setup("running", [command(1, "sleep 100", "running")]),
  completed: setup("completed", [
    command(1, "npm ci", "completed", install, 812), command(2, "true", "completed", "", 65_000), command(3, "make", "completed", lines, 5000),
  ]),
  failed: setup("failed", [command(1, "npm ci", "completed", install, 14_210), command(2, "make test", "failed", "make: *** [test] Error 2\n", 3100)],
    { error: "Worktree setup command failed: make test\nIt ended with code 2, and the rest of this long sentence is here to see how it goes on in the next line of the card." }),
  problem: setup("failed", [command(1, "npm ci", "completed", install, 14_210)], { error: "The folder is gone" }),
  blocked: setup("blocked", [], { blockedSource: { kind: "change_request", forge: "github", number: 128, headRepository: "ann/app" } }),
};
