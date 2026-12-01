import { test } from "node:test";
import assert from "node:assert/strict";
import { classify, codexCommands, codexPolls, codexResults, measureTranscript, splitRows } from "./measure-agent-test-time.mjs";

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

test("a Codex command that yields while running is timed to the poll that returns its exit code", () => {
  const out = (s, call_id, obj) => ({ type: "response_item", timestamp: at(s), payload: { type: "custom_tool_call_output", call_id, output: [{ type: "input_text", text: "Script completed" }, { type: "input_text", text: JSON.stringify(obj) }] } });
  const call = (s, call_id, input) => ({ type: "response_item", timestamp: at(s), payload: { type: "custom_tool_call", call_id, input } });
  const lines = [
    { type: "session_meta", timestamp: at(0), payload: { cwd: "/w/finisher" } },
    call(1, "c1", "text(await tools.exec_command({cmd: `cargo test -p fin-workers`, yield_time_ms: 1000}));"),
    out(2, "c1", { chunk_id: "a", session_id: 7 }),
    call(10, "c2", "text(await tools.write_stdin({session_id:7,chars:\"\",yield_time_ms:1000}));"),
    out(11, "c2", { chunk_id: "b", session_id: 7 }),
    call(30, "c3", "text(await tools.write_stdin({session_id:7,chars:\"\"}));"),
    out(55, "c3", { chunk_id: "c", exit_code: 0 }),
  ];
  assert.deepEqual(measureTranscript(lines).runs.map((r) => [r.cat, r.ms]), [["cargo test -p fin-workers", 54_000]]);
});

test("the plain-text Codex output form is read too", () => {
  assert.deepEqual(codexResults("Chunk ID: x\nProcess running with session ID 12\nOutput:"), [{ session_id: 12 }]);
  assert.deepEqual(codexResults("Process exited with code 0\nOutput:\nok"), [{ exit_code: 0 }]);
  assert.deepEqual(codexPolls({ type: "function_call", name: "write_stdin", arguments: JSON.stringify({ session_id: 12 }) }), [12]);
});

test("splitRows counts runs and takes p50/p75 minutes on each side of the split", () => {
  const at = Date.parse("2026-11-28T12:00:00Z");
  const run = (cat, start, min) => ({ cat, start, ms: min * 60e3 });
  const rows = splitRows([
    run("cargo test -p fin", "2026-11-28T10:00:00Z", 4),
    run("cargo test -p fin", "2026-11-28T11:00:00Z", 2),
    run("cargo test -p fin", "2026-11-28T13:00:00Z", 1),
    run("gates", "2026-11-28T13:00:00Z", 8),
  ], at);
  assert.deepEqual(rows[0], {
    cat: "cargo test -p fin",
    before: { n: 2, p50: 4, p75: 4 },
    after: { n: 1, p50: 1, p75: 1 },
  });
  assert.deepEqual(rows[1].before, { n: 0, p50: null, p75: null });
  assert.equal(rows[1].after.p50, 8);
});

test("each measured run records its start time", () => {
  const t0 = "2026-11-28T10:00:00.000Z";
  const t1 = "2026-11-28T10:02:00.000Z";
  const lines = [
    { type: "assistant", timestamp: t0, message: { content: [{ type: "tool_use", id: "a", name: "Bash", input: { command: "cargo test -p fin" } }] } },
    { type: "user", timestamp: t1, message: { content: [{ type: "tool_result", tool_use_id: "a", content: "ok" }] } },
  ];
  const { runs } = measureTranscript(lines);
  assert.equal(runs[0].start, t0);
  assert.equal(runs[0].ms, 120e3);
});
