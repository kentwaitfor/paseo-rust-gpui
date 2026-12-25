import assert from "node:assert/strict";
import { test } from "node:test";
import { conversation, lastTurnRows } from "./conversation-data.ts";

test("a made conversation is the same each time and has the turns that were asked for", () => {
  const rows = [...conversation(1_000)];
  assert.deepEqual([...conversation(1_000)], rows);
  assert.equal(rows.length, 1_000);
  assert.equal(new Set(rows.map(({ item }) => item.callId ?? item.messageId)).size, 1_000);

  const last = rows.filter(({ turnId }) => turnId === rows.at(-1)?.turnId);
  assert.equal(last.length, lastTurnRows(1_000));
  for (const [at, { item, turnId }] of rows.entries()) {
    assert.equal(item.type === "user_message", turnId !== rows[at - 1]?.turnId);
  }

  const bytes = rows.reduce((sum, row) => sum + JSON.stringify(row).length, 0) / rows.length;
  assert.ok(bytes > 20_000 && bytes < 24_000, `rows have ${bytes} characters on average`);
  const tools = rows.filter(({ item }) => item.type === "tool_call").length;
  assert.ok(tools > 900, `${tools} tool calls`);
});
