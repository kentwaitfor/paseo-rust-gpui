/**
 * Measures an app in which much is open: long chats, a long answer in markdown, a large diff, a terminal with much
 * output, a long file, and several chats beside each other that all receive an answer.
 *
 *   npm run busy-speed                       Paseo's web app in Chromium
 *   npm run busy-speed -- --app <program>    the port's app, built as for `port-speed`
 *   npm run busy-speed -- --only <scene>
 *
 * Chromium draws without a window here, so only compare the two roughly.
 */
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";
import type { DaemonClient } from "@getpaseo/client/internal/daemon-client";
import { type CDPSession, chromium, type Page } from "playwright";
import { drawingOf, type Frame, gapsOf, type Sample, typeInPage, typingOf } from "./app-speed-parts.ts";
import { originalDaemon } from "./daemon.ts";
import { App } from "./port-app.ts";
import { withoutProviders } from "./programs.ts";
import { continueInSandbox } from "./sandbox.ts";
import { save } from "./speed-parts.ts";
import { git, World } from "./world.ts";

const PORT = 47_642;
const TYPED = "A few words about what the agent does next";
const TURNS = 150;
const FILES = 120;
const LINES = 300;
/** One answer with everything that markdown has. */
const MARKDOWN = Array.from(
  { length: 60 },
  (_, at) => `## Part ${at}

Some **bold** and _slanted_ words, \`code\` and [a link](https://example.com/${at}).

- One thing
- Another thing
  - below it

| Name | Value |
| --- | --- |
| first | ${at} |
| second | ${at * 2} |

\`\`\`ts
export function part${at}(value: number): number {
  return value * ${at}; // a note
}
\`\`\`
`,
).join("\n");
const RESULTS = path.join(import.meta.dirname, "..", "speed");
continueInSandbox(RESULTS);

const { values } = parseArgs({ options: { app: { type: "string" }, only: { type: "string" }, picture: { type: "string" } } });

const CODE = Array.from({ length: 25 }, (_, at) => `  const value${at} = compute(${at}, "text ${at}"); // step ${at}`).join("\n");
const TURN = `## What I changed

The parser now keeps **empty lines**, and \`parse()\` returns a list. ${"It reads each line once and keeps its place. ".repeat(6)}

- Added a test for blank input
- Removed the old \`trim\` call

\`\`\`ts
export function parse(text: string): string[] {
${CODE}
  return text.split("\\n");
}
\`\`\`

| File | Lines |
| --- | --- |
| parse.ts | 12 |
| parse.test.ts | 30 |
`;
const ANSWER = Array.from({ length: 900 }, (_, at) => `word${at}${at % 60 === 59 ? "\n\n" : ""}`).join(" ");

/** What a person does in either app. */
interface Hand {
  open(agentId: string): Promise<void>;
  wait(name: string): Promise<number>;
  click(name: string): Promise<void>;
  press(keys: string): Promise<void>;
  drag(from: string, right: number, down: number, to: string): Promise<void>;
  /** Turns the wheel by so many points in each of so many frames. */
  wheel(name: string, points: number, times: number): Promise<void>;
  type(): Promise<Sample>;
  count(): Promise<void>;
  stop(): Promise<Frame[]>;
  usage(): Promise<Sample>;
  picture(file: string): Promise<void>;
  close(): Promise<void>;
}

class PortHand implements Hand {
  readonly #app: App;

  constructor(app: App) {
    this.#app = app;
  }

  async open(agentId: string): Promise<void> {
    await this.click("sidebar-workspace-row");
    await this.click(`workspace-tab-agent_${agentId}`);
  }

  wait = (name: string) => this.#app.ask<number>(`wait ${name}`, "shown");
  click = async (name: string) => void (await this.#app.ask(`click ${name}`, "clicked"));
  press = async (keys: string) => void (await this.#app.ask(`press ${keys}`, "pressed"));
  drag = async (from: string, right: number, down: number, to: string) =>
    void (await this.#app.ask(`drag ${from} ${right} ${down} ${to}`, "dragged"));
  wheel = async (name: string, points: number, times: number) =>
    void (await this.#app.ask(`wheel ${points} ${times} ${name}`, "turned"));

  async type(): Promise<Sample> {
    await this.press("secondary-l");
    return typingOf(await this.#app.ask<number[]>(`type ${TYPED}`, "typed"));
  }

  count = async () => void (await this.#app.ask("frames", "counts"));
  stop = () => this.#app.stop();
  usage = async () => ({ ...(await this.#app.usage()) });
  picture = async () => {};
  close = () => this.#app.close();
}

class PageHand implements Hand {
  readonly #page: Page;
  readonly #address: string;
  #session: Promise<CDPSession> | undefined;

  constructor(page: Page, address: string) {
    this.#page = page;
    this.#address = address;
  }

  #find = (name: string) => this.#page.locator(`[data-testid^="${name}"]`).filter({ visible: true }).first();

  async open(agentId: string): Promise<void> {
    await this.#page.goto(`${this.#address}/h/srv_parity/agent/${agentId}`);
  }

  async wait(name: string): Promise<number> {
    await this.#find(name).waitFor({ timeout: 60_000 });
    return Date.now();
  }

  click = (name: string) => this.#find(name).click();
  press = (keys: string) =>
    this.#page.keyboard.press(keys.split("-").map((key) => ({ secondary: "Control", shift: "Shift" })[key] ?? key).join("+"));

  async drag(from: string, right: number, down: number, to: string): Promise<void> {
    const [start, area] = [await this.#find(from).boundingBox(), await this.#find(to).boundingBox()];
    const { mouse } = this.#page;
    await mouse.move(start!.x + start!.width / 2, start!.y + start!.height / 2);
    await mouse.down();
    await mouse.move(area!.x + area!.width * right, area!.y + area!.height * down, { steps: 20 });
    await delay(100);
    await mouse.up();
  }

  async wheel(name: string, points: number, times: number): Promise<void> {
    await this.#find(name).hover();
    for (let time = 0; time < times; time++) {
      await this.#page.mouse.wheel(0, points);
      await this.#page.evaluate(() => new Promise(requestAnimationFrame));
    }
  }

  type = () => typeInPage(this.#page);

  count = () =>
    this.#page.evaluate(() => {
      const frames: [number, number][] = [];
      const drawn = new MessageChannel();
      const began: number[] = [];
      Object.assign(window, { speedFrames: frames, speedOver: false });
      drawn.port1.onmessage = () => frames.push([began.shift() as number, performance.now()]);
      const next = (): void => {
        began.push(performance.now());
        drawn.port2.postMessage(null);
        if (!(window as unknown as { speedOver: boolean }).speedOver) requestAnimationFrame(next);
      };
      requestAnimationFrame(next);
    });

  stop = () =>
    this.#page.evaluate(() => {
      const own = window as unknown as { speedOver: boolean; speedFrames: [number, number][] };
      own.speedOver = true;
      return own.speedFrames;
    });

  /** Its processor time is that of the page, without what Chromium does in other processes. */
  async usage(): Promise<Sample> {
    this.#session ??= this.#page.context().newCDPSession(this.#page);
    const session = await this.#session;
    await session.send("Performance.enable");
    const { metrics } = await session.send("Performance.getMetrics");
    const metric = (name: string) => metrics.find((one) => one.name === name)?.value ?? Number.NaN;
    return { memoryMb: metric("JSHeapUsedSize") / 2 ** 20, cpuMs: metric("TaskDuration") * 1000 };
  }

  picture = async (file: string) => void (await this.#page.screenshot({ path: file }));
  close = () => this.#page.context().close();
}

interface Made {
  client: DaemonClient;
  long: string;
  others: string[];
  markdown: string;
  answering: string[];
  terminal: string;
}

async function counted(hand: Hand, act: () => Promise<unknown>): Promise<Sample> {
  await delay(1_000);
  const before = await hand.usage();
  await hand.count();
  await act();
  const frames = await hand.stop();
  const after = await hand.usage();
  return {
    ...gapsOf(frames.map(([began]) => began)),
    ...drawingOf(frames),
    cpuMs: after.cpuMs! - before.cpuMs!,
    memoryMb: after.memoryMb!,
  };
}

async function answer(client: DaemonClient, ids: string[]): Promise<void> {
  await Promise.all(ids.map((id) => client.sendMessage(id, "Write a lot")));
  await Promise.all(ids.map((id) => client.waitForFinish(id, 120_000)));
}

const CHAT = "agent-chat-scroll";
type Scene = (hand: Hand, made: Made) => Promise<Record<string, Sample>>;
const SCENES: Record<string, Scene> = {
  async "long-chat"(hand, { client, long }) {
    const from = Date.now();
    await hand.open(long);
    const opened = (await hand.wait("assistant-message")) - from;
    return {
      open: { ms: opened },
      "scroll up": await counted(hand, () => hand.wheel(CHAT, -120, 300)),
      "scroll down": await counted(hand, () => hand.wheel(CHAT, 400, 300)),
      type: await counted(hand, () => hand.type()),
      typed: await hand.type(),
      answer: await counted(hand, async () => {
        for (let turn = 0; turn < 10; turn++) await answer(client, [long]);
      }),
    };
  },
  async "several-chats"(hand, { long, others }) {
    const tab = (id: string) => `workspace-tab-agent_${id}`;
    const chats = [long, ...others];
    await hand.open(long);
    await hand.wait("assistant-message");
    const change = async (rounds: number) => {
      for (let round = 0; round < rounds; round++)
        for (const id of [...chats.slice(1), long]) {
          await hand.click(tab(id));
          await delay(400);
        }
    };
    return { "first time": await counted(hand, () => change(1)), "again": await counted(hand, () => change(4)) };
  },
  async "long-markdown"(hand, { client, markdown }) {
    await hand.open(markdown);
    await hand.wait("message-input-root");
    await delay(1_000);
    return {
      answer: await counted(hand, () => answer(client, [markdown])),
      "scroll up": await counted(hand, () => hand.wheel(CHAT, -120, 300)),
      "scroll fast": await counted(hand, () => hand.wheel(CHAT, -1_500, 60)),
      typed: await hand.type(),
    };
  },
  async "large-diff"(hand, { answering }) {
    await hand.open(answering[0]!);
    await hand.wait("message-input-root");
    await delay(2_000);
    await hand.press("secondary-shift-g");
    await hand.wait("diff-tree-file-0");
    await delay(1_000);
    let opened = 0;
    const open = await counted(hand, async () => {
      const from = Date.now();
      await hand.click("diff-tree-file-0");
      opened = (await hand.wait("diff-file-0")) - from;
    });
    return {
      open: { ms: opened, ...open },
      "scroll down": await counted(hand, () => hand.wheel("git-diff-scroll", 120, 300)),
      "scroll fast": await counted(hand, () => hand.wheel("git-diff-scroll", 1_500, 100)),
    };
  },
  async terminal(hand, { client, answering, terminal }) {
    await hand.open(answering[0]!);
    await hand.click(`workspace-tab-terminal_${terminal}`);
    await delay(2_000);
    return {
      output: await counted(hand, async () => {
        client.sendTerminalInput(terminal, { type: "input", data: "seq 1 300000; echo end-$((1+1))\r" });
        while (!(await client.captureTerminal(terminal)).lines.some((line) => line.includes("end-2"))) await delay(20);
      }),
    };
  },
  async "long-file"(hand, { answering }) {
    await hand.open(answering[0]!);
    await hand.wait("message-input-root");
    await hand.press("secondary-shift-e");
    await hand.wait("file-explorer-row-3");
    await delay(1_000);
    let opened = 0;
    const open = await counted(hand, async () => {
      const from = Date.now();
      await hand.click("file-explorer-row-3");
      opened = (await hand.wait("file-source-editor")) - from;
      await delay(1_000);
    });
    return {
      open: { ms: opened, ...open },
      "scroll down": await counted(hand, () => hand.wheel("file-source-editor", 120, 300)),
      "scroll fast": await counted(hand, () => hand.wheel("file-source-editor", 3_000, 100)),
    };
  },
  async panes(hand, { client, answering }) {
    const [first, second, third] = answering as [string, string, string];
    await hand.open(first);
    await hand.wait("message-input-root");
    await delay(2_000);
    const tab = (id: string) => `workspace-tab-agent_${id}`;
    // The third one below the first, and the second one beside it.
    await hand.drag(tab(third), 0.5, 0.95, "workspace-pane-");
    await delay(1_000);
    await hand.drag(tab(second), 0.95, 0.5, "workspace-pane-");
    await delay(1_000);
    return { answer: await counted(hand, () => answer(client, answering)), typed: await hand.type() };
  },
};

async function fill(world: World, client: DaemonClient): Promise<Made> {
  await client.fetchAgents({ subscribe: {} });
  const { workspace } = await client.openProject(world.repo);
  const make = async (title: string, providerOptions: Record<string, unknown>) =>
    (
      await client.createAgent({
        provider: "mock", cwd: world.repo, workspaceId: workspace!.id, title, modeId: "load-test", model: "e2e-fast-stream",
        providerOptions,
      })
    ).id;
  // First what is reached through its tab, because later tabs may lie outside the window.
  const answering: string[] = [];
  for (const name of ["First", "Second", "Third"])
    answering.push(await make(name, { mockStreamingAssistantResponse: ANSWER, mockStreamingAssistantIntervalMs: 8 }));
  const { terminal } = await client.createTerminal(world.repo, "Output", undefined, { workspaceId: workspace!.id });
  // A word every millisecond, so that the long chat is there soon.
  const long = await make("Long chat", { mockStreamingAssistantResponse: TURN, mockStreamingAssistantIntervalMs: 1 });
  const others: string[] = [];
  for (const name of ["Second long chat", "Third long chat"])
    others.push(await make(name, { mockStreamingAssistantResponse: TURN, mockStreamingAssistantIntervalMs: 1 }));
  await Promise.all(
    [long, ...others].map(async (id) => {
      for (let turn = 0; turn < TURNS; turn++) {
        await client.sendMessage(id, `Question ${turn}: what about the empty lines in this file?`);
        await client.waitForFinish(id, 20_000);
      }
    }),
  );
  const markdown = await make("Long markdown", { mockStreamingAssistantResponse: MARKDOWN, mockStreamingAssistantIntervalMs: 2 });
  await mkdir(path.join(world.repo, "many"));
  for (let file = 0; file < FILES; file++) {
    const line = (_: unknown, at: number) => `export const value${at} = { name: "file ${file}", at: ${at} }; // note ${at}`;
    await writeFile(path.join(world.repo, "many", `file${file}.ts`), `${Array.from({ length: LINES }, line).join("\n")}\n`);
  }
  // Just under the megabyte up to which Paseo lets a file be edited, and the first file below the three folders.
  const lines = Array.from({ length: 14_000 }, (_, at) => `export const value${at} = compute(${at}, "text"); // line ${at}`);
  await writeFile(path.join(world.repo, "a-long-file.ts"), `${lines.join("\n")}\n`);
  await git(world.repo, "add", "a-long-file.ts");
  await git(world.repo, "commit", "-q", "-m", "Add a long file");
  return { client, long, others, markdown, answering, terminal: terminal!.id };
}

const world = await World.create(
  originalDaemon(), "busy-speed", { PASEO_WEB_UI_ENABLED: "1", PATH: withoutProviders("/usr/bin:/bin") }, PORT,
);
const browser = values.app ? null : await chromium.launch();
const results: Record<string, Record<string, Sample>> = {};
try {
  const made = await fill(world, await world.connect());
  console.log("Ready");
  const start = async (): Promise<Hand> => {
    if (!browser) {
      const app = new App(path.resolve(values.app!), world);
      await app.hear("painted");
      await app.ask("wait sidebar-workspace-row", "shown");
      return new PortHand(app);
    }
    const page = await (await browser.newContext({ viewport: { width: 1200, height: 800 } })).newPage();
    await page.addInitScript((endpoint) => {
      const time = "2026-01-01T00:00:00.000Z";
      const connection = { id: `direct:${endpoint}`, type: "directTcp", endpoint };
      const host = {
        serverId: "srv_parity", label: "parity-host", connections: [connection], preferredConnectionId: connection.id,
        createdAt: time, updatedAt: time,
      };
      localStorage.setItem("@paseo:daemon-registry", JSON.stringify([host]));
      localStorage.setItem("@paseo:onboarding", JSON.stringify({ completedAt: time }));
    }, `127.0.0.1:${world.daemon.port}`);
    return new PageHand(page, `http://127.0.0.1:${world.daemon.port}`);
  };
  for (const [name, scene] of Object.entries(SCENES)) {
    if (values.only && values.only !== name) continue;
    const hand = await start();
    try {
      results[name] = await scene(hand, made);
      console.log(name);
      console.table(results[name]);
    } catch (error) {
      console.error(name, error);
      process.exitCode = 1;
    } finally {
      if (values.picture) await hand.picture(`${values.picture}-${name}.png`);
      await hand.close();
    }
  }
} finally {
  await browser?.close();
  await world.dispose();
}
await save(path.join(RESULTS, `${values.app ? "port" : "web"}-${process.platform}-busy.json`), results);
