// An agent for tests, over ACP. It has the made-up sessions of the JSON file that it is started with, as a list of
// `{ sessionId, cwd, title, updatedAt, prompts }`. While there is no such file it lists nothing and says so.
const { readFileSync } = require("node:fs");
const readline = require("node:readline");

const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: "2.0", ...message })}\n`);
const sessions = () => JSON.parse(readFileSync(process.argv[2], "utf8"));

const answers = {
  initialize: () => ({
    protocolVersion: 1,
    agentCapabilities: { loadSession: true, sessionCapabilities: { list: {} } },
    authMethods: [],
  }),
  "session/new": () => ({ sessionId: "new-session" }),
  "session/list": ({ cwd }) => ({
    sessions: sessions()
      .filter((session) => !cwd || session.cwd === cwd)
      .map(({ prompts, ...session }) => session),
  }),
  "session/load": ({ sessionId }) => {
    const { prompts } = sessions().find((session) => session.sessionId === sessionId);
    const say = (sessionUpdate, text, messageId) =>
      send({ method: "session/update", params: { sessionId, update: { sessionUpdate, messageId, content: { type: "text", text } } } });
    prompts.forEach((prompt, turn) => {
      say("user_message_chunk", prompt, `prompt-${turn}`);
      say("agent_message_chunk", "Done.", `answer-${turn}`);
    });
    return {};
  },
};

readline.createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method, params } = JSON.parse(line);
  if (id === undefined) return;
  try {
    send({ id, result: answers[method]?.(params) ?? {} });
  } catch {
    send({ id, error: { code: -32000, message: "The made-up sessions can't be read" } });
  }
});
