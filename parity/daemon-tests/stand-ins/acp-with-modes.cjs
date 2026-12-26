// An ACP agent with two modes and two models. It gives the conversation another title and changes
// the mode by itself when a message says "change".
const readline = require("node:readline");

if (process.argv.includes("--version")) {
  console.log("1.5.25");
  process.exit(0);
}

const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
const offer = {
  models: {
    currentModelId: "m1",
    availableModels: [
      { modelId: "m1", name: "M1" },
      { modelId: "m2", name: "M2" },
    ],
  },
  modes: {
    currentModeId: "ask",
    availableModes: [
      { id: "ask", name: "Ask" },
      { id: "code", name: "Code" },
    ],
  },
};

readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (id === undefined) return;
  const update = (update) => send({ method: "session/update", params: { sessionId: "s", update } });
  switch (method) {
    case "initialize":
      send({ id, result: { protocolVersion: 1, agentCapabilities: { loadSession: true }, authMethods: [] } });
      return;
    case "session/new":
      send({ id, result: { sessionId: "s", ...offer } });
      return;
    case "session/load":
      send({ id, result: offer });
      return;
    case "session/prompt":
      if (params.prompt.some((block) => block.text === "change")) {
        update({ sessionUpdate: "current_mode_update", currentModeId: "code" });
        update({ sessionUpdate: "session_info_update", title: "The agent's title" });
      }
      update({ sessionUpdate: "agent_message_chunk", content: { type: "text", text: "ok" } });
      send({ id, result: { stopReason: "end_turn" } });
      return;
    default:
      send({ id, result: {} });
  }
});
