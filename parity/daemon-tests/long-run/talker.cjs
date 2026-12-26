// An agent program for the long run. It speaks the Agent Client Protocol, has no model and needs no network.
//   TALK <n>   says "1 2 3 ... n " in many small parts, so that a lost or repeated part shows
//   anything else is said back
const readline = require("node:readline");

const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
/** What stops the turn of each session. */
const stops = new Map();

async function talk(sessionId, prompt) {
  const count = Number(/^TALK (\d+)/.exec(prompt)?.[1] ?? 0);
  const parts = count > 0 ? Array.from({ length: count }, (_, index) => `${index + 1} `) : [prompt];
  let stopped = false;
  stops.set(sessionId, () => (stopped = true));
  for (const text of parts) {
    if (stopped) break;
    const update = { sessionUpdate: "agent_message_chunk", content: { type: "text", text } };
    send({ method: "session/update", params: { sessionId, update } });
    await new Promise((resolve) => setTimeout(resolve, 2));
  }
  stops.delete(sessionId);
  return { stopReason: stopped ? "cancelled" : "end_turn" };
}

readline.createInterface({ input: process.stdin }).on("line", async (line) => {
  const { id, method, params } = JSON.parse(line);
  if (method === "session/cancel") stops.get(params.sessionId)?.();
  if (id === undefined) return;
  const answers = {
    initialize: () => ({ protocolVersion: 1, agentCapabilities: { loadSession: true }, authMethods: [] }),
    "session/new": () => ({ sessionId: `talk-${process.pid}-${Date.now()}` }),
    "session/prompt": () => talk(params.sessionId, params.prompt.map((block) => block.text ?? "").join("")),
  };
  send({ id, result: (await answers[method]?.()) ?? {} });
});
