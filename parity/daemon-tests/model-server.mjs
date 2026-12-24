// A scripted stand-in for the model behind `claude` and `codex`. It answers their model requests on
// localhost, so the real programs run with no account and nothing leaves the machine:
//   /v1/messages    Anthropic Messages, for claude
//   /v1/responses   OpenAI Responses, for codex
//
// The last user text picks the reply:
//   RUN <command>        ask to run a shell command, then report its result
//   ASKRUN <command>     the same, and ask the user for more rights first (codex only)
//   TOOL <name> <json>   say something, then use a tool with this input
//   ASK                  ask the user a multiple-choice question (claude only)
//   PLAN                 write a plan with two steps (codex only)
//   THINK                think, then answer
//   SLOW                 stream words until the caller hangs up
//   HALF                 stream text with half of a surrogate pair
//   BROKEN               refuse the request
//   anything else        list every user text in the request, which shows what the program remembers
//
// Two prompts of Paseo's own tests are understood too: "exactly this shell command ... `<command>`",
// and those that begin with "Count from".
//
// With --paseo it answers any other prompt as Paseo's own fake provider does, see stand-ins/replies.ts.
//
// Usage: node model-server.mjs [--paseo] [request-log]. Prints its port, and ends when its input ends.
import { appendFileSync } from "node:fs";
import { createServer } from "node:http";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import { commandIn, replyTo } from "./stand-ins/replies.ts";

const { values: options, positionals } = parseArgs({
  allowPositionals: true,
  options: { paseo: { type: "boolean", default: false } },
});
const log = positionals[0];
const SCAFFOLDING = /^\s*<(system-reminder|environment_context|user_instructions|permissions|INSTRUCTIONS)/;
const textOf = (content) =>
  typeof content === "string" ? content : (content ?? []).map((block) => block.text ?? "").join("");

const QUESTION = {
  question: "Which colour?",
  header: "Colour",
  options: ["Red", "Blue"].map((label) => ({ label, description: `Pick ${label}` })),
};

/** Each protocol turns its request into `{ user: string[], result?: { text, failed } }`. */
const protocols = {
  "/v1/messages": {
    read({ messages }) {
      const blocks = ({ content }) =>
        typeof content === "string" ? [{ type: "text", text: content }] : content;
      const fromUser = messages.filter((message) => message.role === "user");
      const result = blocks(fromUser.at(-1)).findLast((block) => block.type === "tool_result");
      return {
        user: fromUser.flatMap(blocks).filter((block) => block.type === "text").map(textOfBlock),
        result: result && { text: textOf(result.content), failed: result.is_error === true },
      };
    },
    *reply(plan, id, { model }) {
      const usage = { input_tokens: 1200, cache_read_input_tokens: 1000, cache_creation_input_tokens: 100, output_tokens: 1 };
      const message = { id: `msg_${id}`, type: "message", role: "assistant", model, content: [] };
      const event = (type, data) => ({ event: type, data: { type, ...data } });
      yield event("message_start", {
        message: { ...message, stop_reason: null, stop_sequence: null, usage },
      });
      let index = 0;
      if (plan.think) {
        yield event("content_block_start", { index, content_block: { type: "thinking", thinking: "", signature: "" } });
        for (const thinking of plan.think) yield event("content_block_delta", { index, delta: { type: "thinking_delta", thinking } });
        yield event("content_block_delta", { index, delta: { type: "signature_delta", signature: "c2ln" } });
        yield event("content_block_stop", { index });
        index++;
      }
      if (plan.first) {
        yield event("content_block_start", { index, content_block: { type: "text", text: "" } });
        yield event("content_block_delta", { index, delta: { type: "text_delta", text: plan.first } });
        yield event("content_block_stop", { index });
        index++;
      }
      const content_block = plan.tool
        ? { type: "tool_use", id: `toolu_${id}`, name: plan.tool.name, input: {} }
        : { type: "text", text: "" };
      yield event("content_block_start", { index, content_block });
      const delta = (value) => event("content_block_delta", { index, delta: value });
      if (plan.tool) {
        const whole = JSON.stringify(plan.tool.input), half = Math.ceil(whole.length / 2);
        yield delta({ type: "input_json_delta", partial_json: whole.slice(0, half) });
        yield delta({ type: "input_json_delta", partial_json: whole.slice(half) });
      }
      for (const text of plan.texts ?? []) yield delta({ type: "text_delta", text });
      yield event("content_block_stop", { index });
      const stop_reason = plan.tool ? "tool_use" : "end_turn";
      yield event("message_delta", {
        delta: { stop_reason, stop_sequence: null },
        usage: { output_tokens: 34 },
      });
      yield event("message_stop", {});
    },
    shell: (command) => ({ name: "Bash", input: { command, description: "Run the scripted command" } }),
    ask: (question) => ({
      name: "AskUserQuestion",
      input: { questions: [{ ...question, multiSelect: false }] },
    }),
  },

  "/v1/responses": {
    read({ input }) {
      const last = input.at(-1);
      return {
        user: input.filter((item) => item.role === "user").map((item) => textOf(item.content)),
        result: last.type === "function_call_output" && { text: textOf(last.output), failed: false },
      };
    },
    *reply(plan, id) {
      const event = (type, data) => ({ event: type, data: { type, ...data } });
      const response = { id: `resp_${id}` };
      yield event("response.created", { response });
      let item;
      if (plan.think) {
        const r = { type: "reasoning", id: `rs_${id}` };
        yield event("response.output_item.added", { output_index: 0, item: { ...r, summary: [] } });
        const at = { item_id: r.id, output_index: 0, summary_index: 0 };
        yield event("response.reasoning_summary_part.added", { ...at, part: { type: "summary_text", text: "" } });
        for (const delta of plan.think) yield event("response.reasoning_summary_text.delta", { ...at, delta });
        yield event("response.output_item.done", { output_index: 0, item: { ...r, summary: [{ type: "summary_text", text: plan.think.join("") }] } });
      }
      if (plan.tool) {
        const { name, input } = plan.tool;
        item = { type: "function_call", id: `fc_${id}`, call_id: `call_${id}`, name, arguments: JSON.stringify(input) };
      } else {
        const message = { type: "message", id: `msg_${id}`, role: "assistant" };
        yield event("response.output_item.added", { output_index: 0, item: { ...message, content: [] } });
        const where = { item_id: message.id, output_index: 0, content_index: 0 };
        let text = "";
        for (const delta of plan.texts) {
          text += delta;
          yield event("response.output_text.delta", { ...where, delta });
        }
        item = { ...message, content: [{ type: "output_text", text }] };
      }
      yield event("response.output_item.done", { output_index: 0, item });
      const usage = { input_tokens: 1200, input_tokens_details: { cached_tokens: 1000 }, output_tokens: 34, output_tokens_details: { reasoning_tokens: 10 }, total_tokens: 1234 };
      yield event("response.completed", { response: { ...response, usage } });
    },
    shell: (command) => ({ name: "exec_command", input: { cmd: command } }),
  },
};

const textOfBlock = (block) => block.text;

function* ticks() {
  while (true) yield "tick ";
}

function script(protocol, body) {
  const { user, result } = protocol.read(body);
  if (result) return { texts: [`${result.failed ? "REFUSED" : "RESULT"}: ${result.text}`] };
  const heard = user.filter((text) => !SCAFFOLDING.test(text)).map((text) => text.trim());
  const prompt = heard.at(-1) ?? "";
  if (prompt === "ASK") return { tool: protocol.ask(QUESTION) };
  const command = /^RUN (.+)$/s.exec(prompt)?.[1] ?? /exactly this shell command.*`(.+)`/.exec(prompt)?.[1];
  if (command) return { tool: protocol.shell(command) };
  if (prompt === "SLOW" || prompt.startsWith("Count from")) return { texts: ticks(), slow: true };
  const asked = /^ASKRUN (.+)$/s.exec(prompt)?.[1];
  if (asked) return { tool: { name: "exec_command", input: { cmd: asked, sandbox_permissions: "require_escalated", justification: "May I?" } } };
  if (prompt === "THINK") return { think: ["**Looking** ", "at it"], texts: ["Thought ", "about it"] };
  const tool = /^TOOL (\w+) (.+)$/s.exec(prompt);
  if (tool) return { first: "Using it. ", tool: { name: tool[1], input: JSON.parse(tool[2]) } };
  if (prompt === "PLAN") return { tool: { name: "update_plan", input: { explanation: "Two steps", plan: [{ step: "First", status: "completed" }, { step: "Second", status: "in_progress" }] } } };
  if (prompt === "BROKEN") return { broken: true };
  if (prompt === "HALF") return { texts: ["before \ud83d after"] };
  if (options.paseo) {
    if (/emit a turn failure/i.test(prompt)) return { broken: true };
    const wanted = commandIn(prompt);
    return wanted ? { tool: protocol.shell(wanted) } : { texts: [replyTo(prompt, heard.slice(0, -1))] };
  }
  return { texts: [`HEARD: ${heard.join(" | ")}`] };
}

let sequence = 0;

const server = createServer(async (request, response) => {
  let raw = "";
  for await (const chunk of request) raw += chunk;
  const { pathname } = new URL(request.url, "http://localhost");
  if (log) appendFileSync(log, `${JSON.stringify({ method: request.method, pathname, body: raw && JSON.parse(raw) })}\n`);
  const protocol = request.method === "POST" && Object.hasOwn(protocols, pathname) && protocols[pathname];
  if (!protocol) {
    response.writeHead(404, { "content-type": "application/json" });
    response.end(JSON.stringify({ type: "error", error: { type: "not_found_error", message: "" } }));
    return;
  }
  const body = JSON.parse(raw);
  if (pathname === "/v1/messages" && !body.stream) {
    const bad = body.model.includes("nonsense");
    response.writeHead(bad ? 404 : 200, { "content-type": "application/json" });
    return response.end(JSON.stringify(bad ? { type: "error", error: { type: "not_found_error", message: `model: ${body.model}` } } : { id: "msg_check", type: "message", role: "assistant", model: body.model, content: [{ type: "text", text: "ok" }], stop_reason: "end_turn", stop_sequence: null, usage: { input_tokens: 1, output_tokens: 1 } }));
  }
  const plan = script(protocol, body);
  if (plan.broken) {
    response.writeHead(400, { "content-type": "application/json" });
    return response.end(JSON.stringify({ error: { message: "The scripted model refuses", type: "invalid_request_error" } }));
  }
  response.writeHead(200, { "content-type": "text/event-stream" });
  for (const { event, data } of protocol.reply(plan, ++sequence, body)) {
    if (response.destroyed) return;
    if (event) response.write(`event: ${event}\n`);
    response.write(`data: ${typeof data === "string" ? data : JSON.stringify(data)}\n\n`);
    if (plan.slow) await sleep(50);
  }
  response.end();
});
// The programs reuse idle connections; closing one under them would add a retry to a test.
server.keepAliveTimeout = 120_000;
server.listen(0, "127.0.0.1", () => console.log(server.address().port));
// Ends with the test that started it.
process.stdin.resume().on("end", () => process.exit(0));
