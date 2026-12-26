// One of the two daemons of daemon-random, with everything that the actions so far made there.
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { DaemonClient } from "../support/daemon-client.ts";
import { TestDaemon } from "../support/daemon-program.ts";
import { git } from "../support/git-work.ts";
import { Masks } from "./masks.ts";

export type Action = { do: string } & Record<string, unknown>;

interface Workspace {
  id: string;
  folder: string;
}

/** The place of an action was taken by nothing, because there is nothing yet that it could be about. */
const NOTHING = "nothing to do";
const PROVIDER = { provider: "codex", model: "gpt-5.4-mini" } as const;
const MODES = ["auto", "full-access", "read-only"];
const PROMPTS = {
  hello: "Hello",
  long: "Tell me about the quick brown fox and the lazy dog",
  fails: "Emit a turn failure.",
  runs: "run: echo done",
  // Codex asks before it writes, unless the mode lets it.
  asks: "run: echo done > made-by-agent.txt",
  // The turn goes on until somebody stops it.
  slow: "run: sleep 600",
};

/** What Paseo's app says that it can do, besides what every client of its version can. */
const APP = {
  [CLIENT_CAPS.projectlessWorkspaces]: true,
  [CLIENT_CAPS.workspaceArchiveWarnings]: true,
  [CLIENT_CAPS.providerSubagentArchive]: true,
};

export class Side {
  readonly #original: boolean;
  readonly #root = realpathSync(mkdtempSync(path.join(tmpdir(), "daemon-random-")));
  readonly #masks: Masks;
  #daemon!: TestDaemon;
  #client!: DaemonClient;
  #clients = 0;
  readonly #projects: string[] = [];
  readonly #workspaces: Workspace[] = [];
  readonly #agents: string[] = [];
  readonly #terminals: string[] = [];
  /** Agents that got the prompt whose turn does not end by itself. */
  readonly #slow = new Set<string>();

  private constructor(original: boolean) {
    this.#original = original;
    this.#masks = new Masks(this.#root);
  }

  static async start(original: boolean): Promise<Side> {
    const side = new Side(original);
    side.#prepare();
    await side.#open();
    return side;
  }

  #prepare(): void {
    const home = path.join(this.#root, "home");
    const work = path.join(this.#root, "work");
    for (const folder of [home, path.join(work, "repo", "src"), path.join(work, "plain")]) mkdirSync(folder, { recursive: true });
    const settings = "[user]\n  name = Test\n  email = test@example.com\n[init]\n  defaultBranch = main\n[commit]\n  gpgsign = false\n";
    writeFileSync(path.join(home, ".gitconfig"), settings);
    writeFileSync(path.join(work, "plain", "a.txt"), "plain\n");
    const repo = path.join(work, "repo");
    for (const [name, text] of [["a.txt", "one\ntwo\n"], ["src/b.txt", "three\n"], [".gitignore", "ignored\n"]] as const) {
      writeFileSync(path.join(repo, name), text);
    }
    const own = ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"];
    git(repo, ["init", "-q", "-b", "main"]);
    git(repo, ["add", "-A"]);
    git(repo, [...own, "commit", "-q", "-m", "First"]);
    git(repo, ["branch", "other"]);
  }

  async #open(): Promise<void> {
    this.#daemon = await TestDaemon.start({
      original: this.#original,
      paseoHomeRoot: path.join(this.#root, "home"),
      workDir: path.join(this.#root, "work"),
    });
    await this.#connect();
  }

  async #connect(): Promise<void> {
    this.#clients += 1;
    // Every second client is an older one, which can do less than Paseo's app.
    const capabilities = this.#clients % 2 === 1 ? APP : undefined;
    const clientId = `random_${this.#original}_${this.#clients}`;
    this.#client = new DaemonClient({ url: this.#daemon.url, clientId, capabilities });
    await this.#client.connect();
    // As Paseo's app does. It also lets a daemon watch the repositories.
    await this.#client.fetchAgents({ subscribe: {} });
    await this.#client.fetchWorkspaces({ subscribe: {} });
  }

  async close(): Promise<void> {
    await this.#client.close();
    await this.#daemon.close();
    rmSync(this.#root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }

  log(): string {
    return this.#daemon.log();
  }

  /** What the client gets for it: a reply or a refusal. */
  async act(action: Action): Promise<unknown> {
    try {
      return this.#masks.hide({ reply: (await this.#do(action)) ?? null });
    } catch (error) {
      return this.#masks.hide({ refused: (error as Error).message });
    }
  }

  async #do(action: Action): Promise<unknown> {
    const client = this.#client;
    const pick = <T>(all: readonly T[], name: string): T | undefined => all[(action[name] as number) % all.length];
    const project = pick(this.#projects, "project");
    const workspace = pick(this.#workspaces, "workspace");
    const agent = pick(this.#agents, "agent");
    const terminal = pick(this.#terminals, "terminal");
    const text = action.text as string;
    const isOn = action.on as boolean;
    switch (action.do) {
      case "openProject": {
        const reply = await client.openProject(path.join(this.#root, "work", action.folder as string));
        this.#keep(reply.workspace);
        return reply;
      }
      case "addProject": {
        const reply = await client.addProject(path.join(this.#root, "work", action.folder as string));
        if (reply.project && !this.#projects.includes(reply.project.projectId)) this.#projects.push(reply.project.projectId);
        return reply;
      }
      case "createWorktree": {
        const cwd = path.join(this.#root, "work", "repo");
        const isNew = { action: "branch-off", branchName: text } as const;
        const known = { action: "checkout", refName: text } as const;
        const reply = await client.createWorkspace({ source: { kind: "worktree", cwd, ...(isOn ? isNew : known) } });
        this.#keep(reply.workspace);
        return reply;
      }
      case "restart":
        await client.close();
        await this.#daemon.close();
        return await this.#open();
      case "reconnect":
        await client.close();
        return await this.#connect();
      case "makeFile":
        writeFileSync(path.join(this.#root, "work", "repo", text), `${String(action.number)}\n`);
        return;
    }
    if (project !== undefined) {
      switch (action.do) {
        case "renameProject":
          return await client.renameProject(project, text || null);
        case "removeProject":
          return await client.removeProject(project);
      }
    }
    if (workspace !== undefined) {
      const { id, folder: cwd } = workspace;
      switch (action.do) {
        case "archiveWorkspace":
          return await client.archiveWorkspace(id, undefined, { force: isOn });
        case "undoArchive":
          return await client.undoWorkspaceArchive(id);
        case "restoreWorkspace":
          return await client.restoreWorkspace(id);
        case "inspectRecovery":
          return await client.inspectWorkspaceRecovery(id);
        case "titleWorkspace":
          return await client.setWorkspaceTitle(id, text || null);
        case "pinWorkspace":
          return await client.setWorkspacePinned(id, isOn);
        case "markUnread":
          return await client.markWorkspaceUnread(id);
        case "clearUnread":
          return await client.clearWorkspaceAttention(id);
        case "labelWorkspace":
          return await client.setWorkspaceLabel({ workspaceId: id, label: { name: text, color: "blue" }, assigned: isOn });
        case "createAgent": {
          const prompt = action.prompt ? PROMPTS[action.prompt as keyof typeof PROMPTS] : undefined;
          const modeId = pick(MODES, "mode");
          const created = await client.createAgent({ ...PROVIDER, cwd, workspaceId: id, modeId, ...(prompt && { initialPrompt: prompt }) });
          this.#agents.push(created.id);
          if (action.prompt === "slow") this.#slow.add(created.id);
          // How far it is by now is up to chance.
          return { id: created.id };
        }
        case "createTerminal": {
          const reply = await client.createTerminal(cwd, text || undefined, undefined, { workspaceId: id });
          if (reply.terminal) this.#terminals.push(reply.terminal.id);
          return reply;
        }
        case "writeFile": {
          const file = await client.readFile(cwd, text);
          const { modifiedAt: expectedModifiedAt } = file as unknown as { modifiedAt: string };
          return await client.writeFile({ cwd, path: text, content: `${String(action.number)}\n`, expectedModifiedAt });
        }
        case "createEntry":
          return await client.createFileEntry({ cwd, parentPath: isOn ? "src" : ".", name: text, kind: "file" });
        case "renameEntry":
          return await client.renameFileEntry({ cwd, path: text, name: action.name as string });
        case "duplicateEntry":
          return await client.duplicateFileEntry({ cwd, path: text });
        case "deleteEntry":
          return await client.deleteFileEntry({ cwd, path: text });
        case "commit":
          return await client.checkoutCommit(cwd, { message: `Change ${text}`, addAll: isOn });
        case "discard":
          return await client.checkoutDiscardChanges(cwd, { paths: [text] });
        case "switchBranch":
          return await client.checkoutSwitchBranch(cwd, text);
        case "renameBranch":
          return await client.renameBranch({ cwd, branch: text } as unknown as Parameters<DaemonClient["renameBranch"]>[0]);
        case "stash":
          return await client.stashSave(cwd, {});
        case "unstash":
          return await client.stashPop(cwd, 0);
      }
    }
    if (agent !== undefined) {
      switch (action.do) {
        case "send":
          if (action.prompt === "slow") this.#slow.add(agent);
          await client.sendMessage(agent, PROMPTS[action.prompt as keyof typeof PROMPTS]);
          return;
        case "cancel":
          return await client.cancelAgent(agent);
        case "archiveAgent":
          return await client.archiveAgent(agent);
        case "unarchiveAgent":
          return await client.unarchiveAgent(agent);
        case "deleteAgent":
          return await client.deleteAgent(agent);
        case "nameAgent":
          return await client.updateAgent(agent, { name: text });
        case "setMode":
          return await client.setAgentMode(agent, pick(MODES, "mode")!);
        case "setThinking":
          return await client.setAgentThinkingOption(agent, isOn ? "high" : null);
        case "clearAttention":
          return await client.clearAgentAttention(agent);
        case "refreshAgent":
          await client.refreshAgent(agent);
          return;
        case "answer": {
          const found = await client.fetchAgent(agent);
          const asked = found?.agent.pendingPermissions[0];
          if (!asked) return NOTHING;
          return await client.respondToPermission(agent, asked.id, isOn ? { behavior: "allow" } : { behavior: "deny", message: "No" });
        }
      }
    }
    if (terminal !== undefined) {
      switch (action.do) {
        case "renameTerminal":
          return await client.renameTerminal({ terminalId: terminal, title: text } as unknown as Parameters<DaemonClient["renameTerminal"]>[0]);
        case "killTerminal":
          return await client.killTerminal(terminal);
      }
    }
    return NOTHING;
  }

  #keep(workspace: { id: string; projectId?: string | null; workspaceDirectory: string } | null | undefined): void {
    if (!workspace) return;
    const { id, projectId, workspaceDirectory: folder } = workspace;
    if (!this.#workspaces.some((known) => known.id === id)) this.#workspaces.push({ id, folder });
    if (projectId && !this.#projects.includes(projectId)) this.#projects.push(projectId);
  }

  /** Whether nothing goes on that will end soon. */
  async isQuiet(): Promise<boolean> {
    const found = await Promise.all(this.#agents.map((id) => this.#client.fetchAgent(id).catch(() => null)));
    return found.every((one) => !one || this.#slow.has(one.agent.id) || !["initializing", "running"].includes(one.agent.status));
  }

  /** All that a client can read. */
  async state(): Promise<unknown> {
    const client = this.#client;
    const tried = async (read: () => Promise<unknown>) => {
      try {
        return await read();
      } catch (error) {
        return { refused: (error as Error).message };
      }
    };
    const each = async <T>(all: readonly T[], read: (one: T) => Promise<unknown>) => {
      const found = [];
      for (const one of all) found.push(await tried(() => read(one)));
      return found;
    };
    const folders = [...new Set(this.#workspaces.map(({ folder }) => folder))];
    return this.#masks.hide({
      agents: await each(this.#agents, async (id) => (await client.fetchAgent(id)) ?? null),
      timelines: await each(this.#agents, async (id) => {
        const { entries, ...page } = await client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
        return { ...page, entries };
      }),
      queues: await each(this.#agents, (id) => client.listAgentQueue(id)),
      listed: await tried(async () => this.#inOrder(await client.fetchAgents({ page: { limit: 200 } }))),
      history: await tried(async () => this.#inOrder(await client.fetchAgentHistory({ page: { limit: 200 } }))),
      projects: await tried(async () => (await client.listProjects()).projects),
      workspaces: await tried(async () => (await client.fetchWorkspaces({ page: { limit: 200 } })).entries),
      archived: await tried(() => client.listArchivedWorkspaces({ limit: 50 })),
      labels: await tried(() => client.listWorkspaceLabels()),
      terminals: await tried(() => client.listTerminals()),
      checkouts: await each(folders, (cwd) => client.getCheckoutStatus(cwd)),
      changes: await each(folders, (cwd) => client.getCheckoutDiff(cwd, { mode: "uncommitted" })),
      files: await each(folders, async (cwd) => {
        // They come in the order of their times.
        const { entries, ...folder } = await client.listDirectory(cwd, ".");
        return { ...folder, entries: entries.toSorted((a, b) => (a.path < b.path ? -1 : 1)) };
      }),
      worktrees: await each(folders, (cwd) => client.listCheckoutWorktrees(cwd)),
    });
  }

  /** The two daemons give their agents other ids, so these come in the order in which they were made. */
  #inOrder({ entries }: { entries: { agent: { id: string } }[] }): string[] {
    const place = (id: string) => this.#agents.indexOf(id);
    return entries.map(({ agent }) => agent.id).sort((a, b) => place(a) - place(b));
  }
}
