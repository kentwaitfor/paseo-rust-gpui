// An agent for tests, over ACP. Each prompt is a tool call as JSON, and the agent says that it made this call.
const readline = require("node:readline");

const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);

readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (id === undefined) return;
  if (method === "initialize") {
    send({ id, result: { protocolVersion: 1, agentCapabilities: { loadSession: true }, authMethods: [] } });
  } else if (method === "session/new") {
    send({ id, result: { sessionId: "calling-session" } });
  } else if (method === "session/prompt") {
    const call = JSON.parse(params.prompt.map((block) => block.text ?? "").join(""));
    const update = { sessionUpdate: "tool_call", toolCallId: "call", status: "completed", ...call };
    send({ method: "session/update", params: { sessionId: params.sessionId, update } });
    send({ id, result: { stopReason: "end_turn" } });
  } else {
    send({ id, result: {} });
  }
});
