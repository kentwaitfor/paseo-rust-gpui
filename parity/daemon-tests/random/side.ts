// One of the two daemons of daemon-random, with everything that the actions so far made there.
import { CLIENT_CAPS } from "@getpaseo/protocol/client-capabilities";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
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

/** What a client can change in the daemon's settings. */
const SETTINGS: Parameters<DaemonClient["patchDaemonConfig"]>[0][] = [
  { appendSystemPrompt: "Be brief." },
  { appendSystemPrompt: "" },
  { mcp: { injectIntoAgents: false } },
  { browserTools: { enabled: true } },
  { enableTerminalAgentHooks: true },
  { idleRuntimeCleanup: false },
  { autoArchiveAfterMerge: true },
  { resumeOnStartup: true },
  { metadataGeneration: { providers: [PROVIDER] } },
];
type Settings = Awaited<ReturnType<DaemonClient["getDaemonConfig"]>>["config"];
/** What the port says is off, because it comes in the last phase: tools for a browser, usage, and speech. */
const UNLIKE = new Set(["browserTools", "usage", "features", "envOverrides"]);
const without = (value: object, names: string[]) => Object.fromEntries(Object.entries(value).filter(([name]) => !names.includes(name)));
/** Paseo tells a client only about changes in Git where it looked a while ago. The port tells all clients (issue 830). */
const OF_GIT = ["diffStat", "gitRuntime", "githubRuntime", "name", "branch", "project"];
const withoutChanges = (workspace: object) => without(workspace, OF_GIT);
const comparable = ({ tools, ...settings }: Settings) => {
  const { browser: _, ...groups } = tools?.groups ?? {};
  return { ...without(settings, [...UNLIKE]), tools: { ...tools, groups } };
};
/** What a project can say in its `paseo.json`. */
const PROJECT_SETTINGS = [
  { worktree: { setup: ["echo ready > made-by-setup.txt"] } },
  { worktree: { setup: ["echo no", "exit 3"] } },
  { worktree: { teardown: ["echo bye"] } },
  { scripts: { check: { command: "echo checked" } } },
  {},
];
/** What somebody types in a terminal. */
const TYPED = ["echo typed", "cd src", "echo typed > typed.txt", "git checkout -q other", "exit"];
/** It never comes by itself while a series is played. */
const YEARLY = { type: "cron", expression: "0 0 1 1 *", timezone: "UTC" } as const;

/** What Paseo's app says that it can do, besides what every client of its version can. */
const APP = {
  [CLIENT_CAPS.projectlessWorkspaces]: true,
  [CLIENT_CAPS.workspaceArchiveWarnings]: true,
  [CLIENT_CAPS.providerSubagentArchive]: true,
};

/** What a client knows from the messages that came without a question. */
interface Heard {
  agents: Record<string, object>;
  workspaces: Record<string, object>;
  attention: Record<string, unknown>;
}

export class Side {
  readonly #original: boolean;
  readonly #root = realpathSync(mkdtempSync(path.join(tmpdir(), "daemon-random-")));
  readonly #masks: Masks;
  #daemon!: TestDaemon;
  /** Paseo's app, and an older client, which can do less. Both stay connected. */
  readonly #clients: DaemonClient[] = [];
  readonly #heard: Heard[] = [];
  #connections = 0;
  readonly #projects: string[] = [];
  readonly #workspaces: Workspace[] = [];
  readonly #agents: string[] = [];
  readonly #terminals: string[] = [];
  readonly #schedules: string[] = [];
  /** When the state was read. */
  readonly #looks: number[] = [];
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
    const origin = path.join(this.#root, "origin.git");
    git(this.#root, ["clone", "-q", "--bare", repo, origin]);
    git(repo, ["remote", "add", "origin", origin]);
    git(repo, ["fetch", "-q", "origin"]);
    git(repo, ["branch", "-q", "-u", "origin/main", "main"]);
    git(this.#root, ["clone", "-q", origin, "elsewhere"]);
  }

  async #open(): Promise<void> {
    this.#daemon = await TestDaemon.start({
      original: this.#original,
      paseoHomeRoot: path.join(this.#root, "home"),
      workDir: path.join(this.#root, "work"),
    });
    for (const place of [0, 1]) await this.#connect(place);
  }

  async #connect(place: number): Promise<void> {
    this.#connections += 1;
    const clientId = `random_${this.#original}_${this.#connections}`;
    const client = new DaemonClient({ url: this.#daemon.url, clientId, capabilities: place === 0 ? APP : undefined });
    const heard: Heard = { agents: {}, workspaces: {}, attention: {} };
    this.#clients[place] = client;
    this.#heard[place] = heard;
    client.on("agent_update", ({ payload }) => {
      if (payload.kind === "upsert") heard.agents[payload.agent.id] = payload.agent;
      else delete heard.agents[payload.agentId];
    });
    client.on("workspace_update", ({ payload }) => {
      if (payload.kind === "upsert") heard.workspaces[payload.workspace.id] = payload.workspace;
      else delete heard.workspaces[payload.id];
    });
    client.onAgentAttentionRequired(({ agentId, ...news }) => (heard.attention[agentId] = news));
    await client.connect();
    // As Paseo's app does. It also lets a daemon watch the repositories.
    await client.fetchAgents({ subscribe: {} });
    await client.fetchWorkspaces({ subscribe: {} });
  }

  async close(): Promise<void> {
    await this.#leave();
    await this.#daemon.close();
    rmSync(this.#root, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  }

  async #leave(): Promise<void> {
    await Promise.all(this.#clients.map((client) => client.close()));
  }

  log(): string {
    return this.#daemon.log();
  }

  /** What the client gets for it: a reply or a refusal. */
  async act(action: Action): Promise<unknown> {
    const reply = await this.#do(action).then(
      (value) => ({ reply: value ?? null }),
      (error: Error) => ({ refused: error.message }),
    );
    const seen = this.#masks.hide(reply);
    this.#masks.keep();
    return seen;
  }

  /** The other daemon is in the same state. */
  agree(): void {
    this.#masks.keep();
  }

  async #do(action: Action): Promise<unknown> {
    const place = action.second ? 1 : 0;
    const client = this.#clients[place]!;
    const pick = <T>(all: readonly T[], name: string): T | undefined => all[(action[name] as number) % all.length];
    const project = pick(this.#projects, "project");
    const workspace = pick(this.#workspaces, "workspace");
    const agent = pick(this.#agents, "agent");
    const terminal = pick(this.#terminals, "terminal");
    const schedule = pick(this.#schedules, "schedule");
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
        await this.#leave();
        await this.#daemon.close();
        return await this.#open();
      case "reconnect":
        await client.close();
        return await this.#connect(place);
      case "look":
        // At an agent, or away from the app.
        client.sendHeartbeat({
          deviceType: "web",
          focusedAgentId: (isOn && agent) || null,
          lastActivityAt: new Date().toISOString(),
          appVisible: isOn,
        });
        return;
      case "setDaemon":
        return comparable((await client.patchDaemonConfig(pick(SETTINGS, "number")!)).config);
      case "setProject": {
        const repoRoot = path.join(this.#root, "work", "repo");
        const known = await client.readProjectConfig(repoRoot);
        const expectedRevision = known.ok ? known.revision : null;
        return await client.writeProjectConfig({ repoRoot, config: pick(PROJECT_SETTINGS, "number")!, expectedRevision });
      }
      case "pushElsewhere": {
        const elsewhere = path.join(this.#root, "elsewhere");
        const own = ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"];
        git(elsewhere, ["pull", "-q", "--no-rebase", "origin", "main"]);
        writeFileSync(path.join(elsewhere, text), `${String(action.number)} elsewhere\n`);
        git(elsewhere, ["add", "-A", "-f"]);
        git(elsewhere, [...own, "commit", "-q", "--allow-empty", "-m", "Elsewhere"]);
        git(elsewhere, ["push", "-q", "origin", "HEAD:main"]);
        return;
      }
      case "renameLabel":
        return await client.updateWorkspaceLabel({ name: text, newName: action.name as string, color: isOn ? "red" : undefined });
      case "deleteLabel":
        return await client.deleteWorkspaceLabel({ name: text });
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
        case "createSchedule": {
          const config = { ...PROVIDER, cwd, modeId: "full-access", archiveOnFinish: action.number === 1 };
          const target = action.own && agent ? ({ type: "agent", agentId: agent } as const) : ({ type: "new-agent", config } as const);
          const reply = await client.scheduleCreate({
            prompt: PROMPTS[action.prompt as keyof typeof PROMPTS],
            name: text || null,
            cadence: YEARLY,
            target,
            runOnCreate: isOn,
            ...(action.number === 2 && { maxRuns: 1 }),
          });
          if (!reply.schedule) return reply;
          this.#masks.know(reply.schedule.id);
          this.#schedules.push(reply.schedule.id);
          // It begins after the reply.
          const ran = async () => (await client.scheduleInspect({ id: reply.schedule!.id })).schedule!.runs[0]?.endedAt;
          while (isOn && !(await ran())) await delay(20);
          return { error: reply.error };
        }
        case "startScript":
          return this.#started(await client.startWorkspaceScriptWithStatus(id, "check"));
        case "runSetup":
          return await client.runWorkspaceSetup(id);
        case "setBase":
          return await client.setWorkspaceBaseBranch({ workspaceId: id, baseRef: text });
        case "merge":
          return await client.checkoutMerge(cwd, { baseRef: text, strategy: isOn ? "squash" : "merge", requireCleanTarget: true });
        case "mergeFromBase":
          return await client.checkoutMergeFromBase(cwd, { baseRef: text, requireCleanTarget: isOn });
        case "pull":
          return await client.checkoutPull(cwd);
        case "push":
          return await client.checkoutPush(cwd);
        case "refresh":
          return await client.checkoutRefresh(cwd);
        case "createTerminal": {
          const reply = await client.createTerminal(cwd, text || undefined, undefined, { workspaceId: id });
          if (reply.terminal) {
            this.#terminals.push(reply.terminal.id);
            await this.#settled(reply.terminal.id);
          }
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
        case "queue":
          await client.sendMessage(agent, PROMPTS[action.prompt as keyof typeof PROMPTS], { activeTurnBehavior: "queue" });
          return;
        case "withdraw":
        case "promote": {
          const [waiting] = (await client.listAgentQueue(agent)).items;
          if (!waiting) return NOTHING;
          const messageId = (waiting as unknown as { messageId: string }).messageId;
          if (action.do === "withdraw") return await client.withdrawAgentQueueItem(agent, messageId);
          return await client.promoteAgentQueueItem(agent, messageId, "interrupt");
        }
        case "rewind": {
          const { entries } = await client.fetchAgentTimeline(agent, { direction: "tail", limit: 0 });
          const messages = entries.flatMap(({ item }) => (item.type === "user_message" && item.messageId ? [item.messageId] : []));
          const message = pick(messages, "number");
          if (!message) return NOTHING;
          return await client.rewindAgent(agent, message, "conversation");
        }
        case "detach":
          return await client.detachAgent(agent);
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
          return await client.setAgentThinkingOption(agent, text || null);
        case "setModel":
          return await client.setAgentModel(agent, text || null);
        case "clearAttention":
          return await client.clearAgentAttention(agent);
        case "refreshAgent":
          await client.refreshAgent(agent);
          return;
        case "answer": {
          const found = await client.fetchAgent(agent);
          const asked = found?.agent.pendingPermissions[0];
          return await client.respondToPermission(agent, asked?.id ?? "missing", isOn ? { behavior: "allow" } : { behavior: "deny", message: "No" });
        }
      }
    }
    if (terminal !== undefined) {
      switch (action.do) {
        case "renameTerminal":
          return await client.renameTerminal({ terminalId: terminal, title: text } as unknown as Parameters<DaemonClient["renameTerminal"]>[0]);
        case "type":
          client.sendTerminalInput(terminal, { type: "input", data: `${pick(TYPED, "number")!}\r` });
          return await this.#settled(terminal);
        case "killTerminal":
          return await client.killTerminal(terminal);
      }
    }
    if (schedule !== undefined) {
      const about = { id: schedule };
      switch (action.do) {
        case "pauseSchedule":
          return await client.schedulePause(about);
        case "resumeSchedule":
          return await client.scheduleResume(about);
        case "runSchedule":
          return { error: (await client.scheduleRunOnce(about)).error };
        case "deleteSchedule":
          return await client.scheduleDelete(about);
        case "changeSchedule":
          return { error: (await client.scheduleUpdate({ ...about, name: text || null, maxRuns: isOn ? 1 : null })).error };
      }
    }
    return NOTHING;
  }

  /** How far a script is by now is up to chance. */
  #started(reply: { error?: string | null; terminalId?: string | null }): unknown {
    return { error: reply.error };
  }

  /** Waits until the shell of a terminal has nothing more to say. */
  async #settled(terminal: string): Promise<void> {
    const until = Date.now() + 5_000;
    let seen = "";
    let since = Date.now();
    while (Date.now() < until && !(seen && Date.now() - since > 200)) {
      await delay(20);
      const screen = await this.#clients[0]!.captureTerminal(terminal).catch(() => null);
      const text = screen?.lines.join("\n").trim() ?? "gone";
      if (text === seen) continue;
      seen = text;
      since = Date.now();
    }
  }

  #keep(workspace: { id: string; projectId?: string | null; workspaceDirectory: string } | null | undefined): void {
    if (!workspace) return;
    const { id, projectId, workspaceDirectory: folder } = workspace;
    if (!this.#workspaces.some((known) => known.id === id)) this.#workspaces.push({ id, folder });
    if (projectId && !this.#projects.includes(projectId)) this.#projects.push(projectId);
  }

  /** Whether nothing goes on that will end soon. */
  async isQuiet(): Promise<boolean> {
    const client = this.#clients[0]!;
    // A run of a schedule can make an agent.
    for (const id of this.#schedules) {
      const schedule = (await client.scheduleInspect({ id }).catch(() => null))?.schedule;
      for (const { agentId, status } of schedule?.runs ?? []) {
        if (agentId && !this.#agents.includes(agentId)) this.#agents.push(agentId);
        if (status === "running") return false;
      }
    }
    const found = await Promise.all(this.#agents.map((id) => client.fetchAgent(id).catch(() => null)));
    return found.every((one) => !one || this.#slow.has(one.agent.id) || !["initializing", "running"].includes(one.agent.status));
  }

  /** All that a client can read. */
  async state(): Promise<unknown> {
    const [client, older] = this.#clients as [DaemonClient, DaemonClient];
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
        return await client.fetchAgentTimeline(id, { direction: "tail", limit: 0 });
      }),
      queues: await each(this.#agents, (id) => client.listAgentQueue(id)),
      listed: await tried(async () => this.#inOrder(await client.fetchAgents({ page: { limit: 200 } }))),
      history: await tried(async () => this.#lately((await client.fetchAgentHistory({ page: { limit: 200 } })).entries)),
      projects: await tried(async () => (await client.listProjects()).projects),
      workspaces: await tried(async () => {
        const { entries, emptyProjects } = await client.fetchWorkspaces({ page: { limit: 200 } });
        return { entries, emptyProjects };
      }),
      archived: await tried(() => client.listArchivedWorkspaces({ limit: 50 })),
      older: {
        agents: await tried(async () => this.#inOrder(await older.fetchAgents({ page: { limit: 200 } }))),
        workspaces: await tried(async () => (await older.fetchWorkspaces({ page: { limit: 200 } })).entries),
      },
      heard: this.#heard.map(({ agents, workspaces, attention }) => ({
        agents: this.#agents.map((id) => agents[id] ?? null),
        attention: this.#agents.map((id) => attention[id] ?? null),
        workspaces: this.#workspaces.map(({ id }) => (id in workspaces ? withoutChanges(workspaces[id]!) : null)),
      })),
      settings: await tried(async () => comparable((await client.getDaemonConfig()).config)),
      project: await tried(() => client.readProjectConfig(path.join(this.#root, "work", "repo"))),
      setups: await each(this.#workspaces, ({ id }) => client.fetchWorkspaceSetupStatus(id)),
      scripts: await each(this.#workspaces, ({ id }) => client.listWorkspaceScripts(id)),
      schedules: await each(this.#schedules, async (id) => (await client.scheduleInspect({ id })).schedule),
      screens: await each(this.#terminals, async (id) => (await client.captureTerminal(id)).lines),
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

  /** The last changed first. What changed between two looks can have run at once, so its order is chance. */
  #lately(entries: { agent: { id: string; updatedAt: string } }[]): string[] {
    const place = (id: string) => this.#agents.indexOf(id);
    const round = (at: string) => this.#looks.filter((look) => look < Date.parse(at)).length;
    const groups: { id: string; round: number }[][] = [];
    for (const { agent } of entries) {
      const one = { id: agent.id, round: round(agent.updatedAt) };
      if (groups.at(-1)?.[0]!.round === one.round) groups.at(-1)!.push(one);
      else groups.push([one]);
    }
    this.#looks.push(Date.now());
    return groups.flatMap((group) => group.map(({ id }) => id).sort((a, b) => place(a) - place(b)));
  }

  /** The two daemons give their agents other ids, so these come in the order in which they were made. */
  #inOrder({ entries }: { entries: { agent: { id: string } }[] }): string[] {
    const place = (id: string) => this.#agents.indexOf(id);
    return entries.map(({ agent }) => agent.id).sort((a, b) => place(a) - place(b));
  }
}
