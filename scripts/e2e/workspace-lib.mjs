// Helpers of the "workspace" e2e scenario (7G Task 15): the scripted session whose turns run `fin`
// from the session's workspace, the fixtures and the specs it applies.
import { existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { waitSession } from "./agent-lib.mjs";
import { FIN, consoleRpc } from "./lib.mjs";

/** The scenario's steps, in order (each is announced as `step <n>: …`). */
export const STEPS = [
  "fin context and fin guide timeline-basics",
  "a written logo.svg is placed into assets/ by fin asset add",
  "a project file is linked in place, nothing copied",
  "fin asset update replaces the logo, fin undo restores the first",
  "fin apply of six edits with expect.rev, the same spec again is headMoved",
  "fin batch: a 4C edit and an insert in one commit",
  "fin note, and fin context shows it",
  "fin look and a 2-minute fin render; a 12-minute render asks and a person approves",
  "the drafts bin stream sees logo.svg registered once the session is merged",
  "after the session ends, a second session's workspace gc: approved, unregistered files go",
  "paper edit by quote (skipped: no analyzer makes a transcript yet)",
  "D54: schema --registry rows carry id, schema status --output is a schema",
];

/**
 * One child per turn, run in the session's workspace through the fake harness: it reads the steps
 * `cmdFile` holds (`{wait?: path, write?: {path, text}, argv?, stdin?}` each (`wait` holds the turn until the file exists: an approval card expires when its run ends); ids carry the device tag, minted
 * after the server read the script) and runs `fin` for each, then writes every `{code, stdout,
 * stderr}` to `<TMPDIR>/<outName>` (the `child` notice would cap them at 4 KiB). A `write` stands
 * for the built-in agent's `workspace_write`: the file lands in the workspace by the agent's own hand.
 * Where the `agent` profile is enforced (Linux) the child reads only the project folder (with the
 * toolchains) and writes only the workspace and the session's own `TMPDIR`
 * (`<serverData>/agents/<id>/tmp`), so the steps and gates live in the project's `.e2e/` and the
 * results in that `TMPDIR` (#850).
 */
export const RUNNER = [
  'const fs = require("node:fs"), cp = require("node:child_process");',
  "const [fin, cmdFile, outName] = process.argv.slice(1);",
  'if (!process.env.TMPDIR) throw new Error("the runner has no TMPDIR: the session environment sets it");',
  'const steps = JSON.parse(fs.readFileSync(cmdFile, "utf8")), out = [];',
  "for (const s of steps) {",
  "  if (s.wait) { const end = Date.now() + 120000; while (!fs.existsSync(s.wait) && Date.now() < end) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50); }", // a card is answered while the turn is live
  "  if (s.write) fs.writeFileSync(s.write.path, s.write.text);",
  '  if (!s.argv) { out.push({ code: 0, stdout: "", stderr: "" }); continue; }',
  '  const r = cp.spawnSync(fin, s.argv, { encoding: "utf8", input: s.stdin, maxBuffer: 1 << 26 });',
  "  out.push({ code: r.status, stdout: r.stdout, stderr: r.stderr });",
  "}",
  'fs.writeFileSync(require("node:path").join(process.env.TMPDIR, outName), JSON.stringify(out));',
].join("\n");

/** The fake harness's scripts: every session's every turn runs the runner once. */
export function script(cmdFile, outName, turns = 24) {
  const turn = [{ spawn: [process.execPath, "-e", RUNNER, FIN, cmdFile, outName] }, { emit: [{ type: "turnCompleted", stopReason: "endTurn" }] }];
  return [{ name: "workspace", turns: Array.from({ length: turns }, () => turn) }];
}

/** The results of one turn: each step's `{code, stdout, stderr, json}`. */
const parsed = (raw) =>
  JSON.parse(raw).map((r) => {
    let json;
    try {
      json = JSON.parse(r.stdout);
    } catch {
      json = undefined;
    }
    return { ...r, json };
  });

/** Where a session's runner leaves its results: `<serverData>/agents/<id>/tmp/<outName>`, its `TMPDIR`. */
export const resultsOf = (serverData, sessionId, outName) => join(serverData, "agents", sessionId, "tmp", outName);

/**
 * Turns of a session: `begin` prompts it to run the steps, `finish` waits for their results (once
 * the turn ended), `run` is both.
 */
export function turns({ server, cmdFile, outName }) {
  const outFile = (sessionId) => resultsOf(server.serverData, sessionId, outName);
  const begin = async (sessionId, steps) => {
    writeFileSync(cmdFile, JSON.stringify(steps));
    rmSync(outFile(sessionId), { force: true });
    await consoleRpc(server, "agent.session.prompt", { sessionId, text: "next" });
  };
  const run = async (sessionId, steps) => {
    await begin(sessionId, steps);
    return finish(sessionId);
  };
  const finish = async (sessionId) => {
    const file = outFile(sessionId);
    for (let i = 0; i < 1200 && !existsSync(file); i++) await sleep(50);
    if (!existsSync(file)) throw new Error(`the session's turn wrote no results: ${server.stderr().slice(-1500)}`);
    const results = parsed(readFileSync(file, "utf8"));
    await waitSession(server, sessionId, ["idle", "interrupted", "ended"]);
    return results;
  };
  return { begin, run, finish };
}

/** A 16-bit mono WAV at 8 kHz of a quiet tone, `seconds` long (cheap to write, a long timeline for the render rules). */
export function wavBytes(seconds) {
  const rate = 8000;
  const data = Buffer.alloc(rate * 2 * seconds);
  for (let i = 0; i < rate; i++) data.writeInt16LE(Math.round(0.1 * Math.sin((2 * Math.PI * 440 * i) / rate) * 32767), i * 2);
  for (let s = 1; s < seconds; s++) data.copy(data, s * rate * 2, 0, rate * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}

/** A small SVG; `tint` makes a second file with other bytes. */
export const svg = (tint) => `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48"><rect width="64" height="48" fill="${tint}"/></svg>\n`;

/** One line of a `fin apply` edit list or a `fin batch` input. */
export const edit = (cmd, args) => ({ cmd, args });

/** The six edits of step 5, on the images `c1`, `c2` (their ids already tagged). */
export function sixEdits({ c1, c2 }) {
  return [
    edit("track.add", { kind: "video" }),
    edit("marker.add", { at: "1s", label: "m1" }),
    edit("marker.add", { at: "2s", label: "m2" }),
    edit("item.trim", { item: c1, end: "-1s" }),
    edit("effect.add", { item: c2, kind: "blur" }),
    edit("param.set", { target: c2, path: "opacity", value: 0.5 }),
  ];
}

/** A `fin apply` spec. */
export const specOf = (edits, rev) => ({ version: 1, edits, ...(rev === undefined ? {} : { expect: { rev } }) });

/** The jsonl text of a `fin batch` input. */
export const jsonl = (lines) => lines.map((l) => `${JSON.stringify(l)}\n`).join("");
