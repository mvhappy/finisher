import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { RUNNER, STEPS, edit, jsonl, script, sixEdits, specOf, svg, wavBytes } from "./workspace-lib.mjs";

test("the WAV is a valid 8 kHz mono file of the length asked, and cheap", () => {
  const w = wavBytes(3);
  assert.equal(w.toString("ascii", 0, 4), "RIFF");
  assert.equal(w.toString("ascii", 8, 16), "WAVEfmt ");
  assert.equal(w.readUInt32LE(24), 8000);
  assert.equal(w.readUInt32LE(40), 3 * 8000 * 2);
  assert.equal(w.length, 44 + 3 * 8000 * 2);
  assert.ok(wavBytes(12 * 60).length < 12 << 20, "twelve minutes stay under 12 MiB");
  // Every second repeats the first, so the tone is steady.
  assert.deepEqual(w.subarray(44, 44 + 16000), w.subarray(44 + 16000, 44 + 32000));
});

test("the specs: six edits, expect.rev only when given, batch input one line each", () => {
  const edits = sixEdits({ c1: "c1_x", c2: "c2_x" });
  assert.equal(edits.length, 6);
  assert.deepEqual(specOf(edits), { version: 1, edits });
  assert.deepEqual(specOf(edits, 7).expect, { rev: 7 });
  const text = jsonl([edit("a.b", { x: 1 }), edit("c.d", {})]);
  assert.deepEqual(text.trim().split("\n").map((l) => JSON.parse(l).cmd), ["a.b", "c.d"]);
  assert.notEqual(svg("#000"), svg("#fff"));
});

test("the scenario's steps are numbered and announced once each", () => {
  assert.equal(STEPS.length, 12);
  assert.equal(new Set(STEPS).size, STEPS.length);
});

test("the fake harness script runs the runner once per turn", () => {
  const [s] = script("/c.json", "o.json", 5);
  assert.equal(s.turns.length, 5);
  const [spawn, end] = s.turns[0];
  assert.deepEqual(spawn.spawn.slice(1, 3), ["-e", RUNNER]);
  assert.deepEqual(spawn.spawn.slice(-2), ["/c.json", "o.json"]);
  assert.equal(end.emit[0].type, "turnCompleted");
});

test("the runner writes files and runs each command, passing stdin and keeping every result in its TMPDIR", () => {
  const dir = mkdtempSync(join(tmpdir(), "e2e-workspace-test-"));
  try {
    // A stand-in `fin` (run through node, so it works everywhere): prints its arguments and stdin as JSON; `fail` exits 4.
    const fake = join(dir, "fin.mjs");
    writeFileSync(fake, `const a = process.argv.slice(2); let i = ""; process.stdin.on("data", (d) => (i += d)); process.stdin.on("end", () => { console.log(JSON.stringify({ a, i })); process.exit(a[0] === "fail" ? 4 : 0); });\n`);
    const cmd = join(dir, "steps.json");
    // The results go to the session's TMPDIR (#850: the agent profile writes nowhere else outside the workspace).
    const out = join(dir, "out.json");
    writeFileSync(cmd, JSON.stringify([{ write: { path: join(dir, "w.txt"), text: "hi" } }, { argv: [fake, "x", "y"], stdin: "in" }, { argv: [fake, "fail"] }]));
    const r = spawnSync(process.execPath, ["-e", RUNNER, process.execPath, cmd, "out.json"], { encoding: "utf8", env: { ...process.env, TMPDIR: dir } });
    assert.equal(r.status, 0, r.stderr);
    assert.equal(readFileSync(join(dir, "w.txt"), "utf8"), "hi");
    const results = JSON.parse(readFileSync(out, "utf8"));
    assert.deepEqual(results.map((x) => x.code), [0, 0, 4]);
    assert.deepEqual(JSON.parse(results[1].stdout), { a: ["x", "y"], i: "in" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
