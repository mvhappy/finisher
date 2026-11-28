import { test } from "node:test";
import assert from "node:assert/strict";
import { classify, codexCommands, measureTranscript } from "./measure-agent-test-time.mjs";

const at = (s) => `2026-11-27T10:00:${String(s).padStart(2, "0")}.000Z`;

test("classify names test and build runs and ignores reads of the same words", () => {
  assert.equal(classify("cd x && CARGO_TARGET_DIR=t nice -n 10 cargo test -p fin -p fin --no-fail-fast"), "cargo test -p fin");
  assert.equal(classify("rtk cargo nextest run -p fin-store"), "cargo test -p fin-store");
  assert.equal(classify("node scripts/gates.mjs"), "gates");
  assert.equal(classify("pnpm vitest run apps/finisherd/test/analysis-stage.test.ts"), "vitest analysis-stage.test.ts");
  assert.equal(classify("grep -n gates.mjs scripts/*.mjs; cat apps/x/y.test.ts"), null);
});

test("codexCommands reads a function_call's cmd and an exec script's cmd literals", () => {
  assert.deepEqual(codexCommands({ type: "function_call", arguments: JSON.stringify({ cmd: "cargo test -p fin" }) }), ["cargo test -p fin"]);
  assert.deepEqual(codexCommands({ type: "function_call", arguments: JSON.stringify({ command: ["bash", "-lc", "cargo clippy"] }) }), ["bash -lc cargo clippy"]);
  const input = "const r = await tools.exec_command({cmd: `node scripts/gates.mjs`});\nawait tools.exec_command({cmd: \"ls\"});";
  assert.deepEqual(codexCommands({ type: "custom_tool_call", input }), ["node scripts/gates.mjs", "ls"]);
  assert.deepEqual(codexCommands({ type: "function_call", arguments: "{not json" }), []);
});

test("a Claude background run is timed to its task-notification, not its start result", () => {
  const lines = [
    { type: "assistant", timestamp: at(0), message: { content: [{ type: "tool_use", id: "t1", name: "Bash", input: { command: "cargo test -p fin", run_in_background: true } }] } },
    { type: "user", timestamp: at(1), message: { content: [{ type: "tool_result", tool_use_id: "t1" }] } },
    { type: "user", timestamp: at(40), message: { content: "<task-notification>\n<tool-use-id>t1</tool-use-id>\n</task-notification>" } },
  ];
  const { runs } = measureTranscript(lines);
  assert.deepEqual(runs.map((r) => [r.cat, r.ms, r.bg]), [["cargo test -p fin", 40_000, true]]);
});

test("a Codex call is timed to its output by call_id, and --cwd filters sessions", () => {
  const lines = [
    { type: "session_meta", timestamp: at(0), payload: { cwd: "/w/finisher/lane-x" } },
    { type: "response_item", timestamp: at(2), payload: { type: "function_call", call_id: "c1", arguments: JSON.stringify({ cmd: "cargo clippy --workspace" }) } },
    { type: "response_item", timestamp: at(9), payload: { type: "function_call_output", call_id: "c1" } },
  ];
  assert.deepEqual(measureTranscript(lines).runs.map((r) => [r.cat, r.ms]), [["cargo clippy", 7000]]);
  assert.deepEqual(measureTranscript(lines, { cwdFilter: /finisher/ }).runs.length, 1);
  assert.deepEqual(measureTranscript(lines, { cwdFilter: /other-repo/ }).runs, []);
});
