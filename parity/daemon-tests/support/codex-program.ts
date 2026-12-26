import { type ChildProcess, spawn } from "node:child_process";
import { once } from "node:events";
import { createInterface } from "node:readline";

const WAIT_MS = 15_000;

interface Message {
  id?: number;
  method?: string;
  params?: unknown;
  result?: unknown;
  error?: { message: string };
}

/** The real `codex app-server` in PARITY_CODEX, without a daemon. It makes conversations that Paseo did not start. */
export class CodexProgram {
  readonly #child: ChildProcess;
  readonly #messages: Message[] = [];
  #news = Promise.withResolvers<void>();
  #lastId = 0;

  private constructor(child: ChildProcess) {
    this.#child = child;
    createInterface({ input: child.stdout! }).on("line", (line) => {
      this.#messages.push(JSON.parse(line) as Message);
      this.#news.resolve();
      this.#news = Promise.withResolvers();
    });
  }

  /** `codexHome` has its settings and conversations, and nothing of the user. */
  static async start(codexHome: string, cwd: string, env: Record<string, string> = {}): Promise<CodexProgram> {
    const child = spawn(process.env.PARITY_CODEX!, ["app-server"], {
      cwd,
      env: { ...process.env, ...env, HOME: codexHome, CODEX_HOME: codexHome },
      stdio: ["pipe", "pipe", "ignore"],
    });
    const codex = new CodexProgram(child);
    await codex.request("initialize", {
      clientInfo: { name: "import-test", version: "1" },
      capabilities: { experimentalApi: true },
    });
    codex.#write({ method: "initialized" });
    return codex;
  }

  async request(method: string, params: object): Promise<unknown> {
    const id = ++this.#lastId;
    this.#write({ id, method, params });
    const answer = await this.#next((message) => message.id === id && !message.method);
    if (answer.error) throw new Error(`${method}: ${answer.error.message}`);
    return answer.result;
  }

  /** What Codex says once the turn of this conversation is over. */
  async turn(threadId: string, text: string, more: object = {}): Promise<unknown> {
    const before = this.#messages.length;
    await this.request("turn/start", { threadId, input: [{ type: "text", text }], ...more });
    const isEnd = ({ method }: Message) => method === "turn/completed";
    return (await this.#next(isEnd, before)).params;
  }

  async stop(): Promise<void> {
    if (this.#child.exitCode !== null || this.#child.signalCode !== null) return;
    this.#child.kill();
    await once(this.#child, "exit");
  }

  #write(message: Message): void {
    this.#child.stdin!.write(`${JSON.stringify(message)}\n`);
  }

  async #next(is: (message: Message) => boolean, from = 0): Promise<Message> {
    const late = AbortSignal.timeout(WAIT_MS);
    const isLate = once(late, "abort").then(() => {
      throw new Error(`Codex did not answer within ${WAIT_MS} ms`);
    });
    while (true) {
      const found = this.#messages.slice(from).find(is);
      if (found) {
        isLate.catch(() => {});
        return found;
      }
      await Promise.race([this.#news.promise, isLate]);
    }
  }
}
