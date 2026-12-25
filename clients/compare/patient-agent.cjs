// An agent for tests, over ACP. It repeats each prompt, with the size of each picture. A prompt that
// begins with "wait" keeps it busy until somebody stops it.
const readline = require("node:readline");

const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
let waiting = null;

const repeat = (block) =>
  block.type === "image" ? `[${block.mimeType}, ${Buffer.from(block.data, "base64").length} bytes]` : (block.text ?? "");

readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (method === "session/cancel" && waiting !== null) {
    send({ id: waiting, result: { stopReason: "cancelled" } });
    waiting = null;
  }
  if (id === undefined) return;
  if (method === "initialize") {
    const agentCapabilities = { loadSession: true, promptCapabilities: { image: true } };
    send({ id, result: { protocolVersion: 1, agentCapabilities, authMethods: [] } });
  } else if (method === "session/new") {
    send({ id, result: { sessionId: "patient-session" } });
  } else if (method === "session/prompt") {
    const text = params.prompt.map(repeat).join("");
    const content = { type: "text", text: `echo: ${text}` };
    const update = { sessionUpdate: "agent_message_chunk", content };
    send({ method: "session/update", params: { sessionId: params.sessionId, update } });
    if (text.startsWith("wait")) waiting = id;
    else send({ id, result: { stopReason: "end_turn" } });
  } else {
    send({ id, result: {} });
  }
});
