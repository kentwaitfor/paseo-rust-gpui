/** Starts the port's app and asks it how fast it is. */
import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import path from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as delay } from "node:timers/promises";
import { type Frame, usage } from "./app-speed-parts.ts";
import { withoutProviders } from "./programs.ts";
import type { World } from "./world.ts";

const ANSWER_MS = 60_000;

/** The app answers each wish with one line. `clients/paseo-ui/src/measure.rs` lists them. */
export class App {
  readonly process: ChildProcess;
  readonly startedAt = Date.now();
  readonly #lines: AsyncIterator<string>;

  constructor(executable: string, world: World) {
    const home = path.join(world.root, "port-home");
    // On Linux they lead to the screen.
    const screen = ["DISPLAY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "XAUTHORITY"];
    this.process = spawn(executable, [], {
      stdio: ["pipe", "pipe", "inherit"],
      env: {
        ...Object.fromEntries(screen.flatMap((name) => (process.env[name] ? [[name, process.env[name]]] : []))),
        PATH: withoutProviders("/usr/bin:/bin"),
        HOME: home,
        LANG: "en_US.UTF-8",
        TZ: "UTC",
        PASEO_APP_DATA: path.join(home, "app"),
        PASEO_LOCAL_DAEMON: `127.0.0.1:${world.daemon.port}`,
      },
    });
    this.#lines = createInterface({ input: this.process.stdout! })[Symbol.asyncIterator]();
  }

  async hear<Answer>(name: string): Promise<Answer> {
    const line = await Promise.race([this.#lines.next(), delay(ANSWER_MS, undefined, { ref: false })]);
    const answer = line && !line.done ? JSON.parse(line.value) : {};
    if (answer.behind) throw new Error("The window was not in front all the time, so its frames mean nothing");
    if (!(name in answer)) throw new Error(`The app did not tell when it was ${name}: ${JSON.stringify(line)}`);
    return answer[name] as Answer;
  }

  ask<Answer>(wish: string, name: string): Promise<Answer> {
    this.process.stdin!.write(`${wish}\n`);
    return this.hear(name);
  }

  /** When each frame since `frames` began and was drawn. */
  stop = () => this.ask<Frame[]>("stop", "frames");

  usage = () => usage(this.process.pid as number);

  async close(): Promise<void> {
    if (this.process.exitCode !== null || this.process.signalCode !== null) return;
    const exited = once(this.process, "exit");
    this.process.kill("SIGTERM");
    await exited;
  }
}
