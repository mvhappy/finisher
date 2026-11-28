import { test } from "node:test";
import assert from "node:assert/strict";
import { jobsFrom, runStep, runSteps } from "./gate-runner.mjs";
import { steps } from "./gates.mjs";

const P = { parallel: true };
const A = { alone: true };

/** A fake run: each step `[name, [ms, status]]` takes ms, and the log records starts and ends. */
function fake() {
  const log = [];
  let live = 0;
  let peak = 0;
  const liveSerial = new Set();
  const run = async (step) => {
    const [name, [ms, status = 0]] = step;
    live++;
    peak = Math.max(peak, live);
    if (!step[2]?.parallel) {
      assert.equal(liveSerial.size, 0, `${name} overlapped serial ${[...liveSerial]}`);
      liveSerial.add(name);
    }
    log.push(`start ${name}`);
    await new Promise((r) => setTimeout(r, ms));
    log.push(`end ${name}`);
    liveSerial.delete(name);
    live--;
    return { status, output: Buffer.from(`${name}\n`) };
  };
  return { log, run, peak: () => peak };
}

test("output comes in list order, whatever order the steps end in", async () => {
  const steps = [["a", [30], P], ["b", [1], P], ["s1", [5]], ["c", [1], P], ["s2", [1]]];
  const f = fake();
  const printed = [];
  const results = await runSteps(steps, { jobs: 3, run: f.run, print: (s, r) => printed.push(r.output.toString()) });
  assert.deepEqual(printed, ["a\n", "b\n", "s1\n", "c\n", "s2\n"]);
  assert.equal(results.length, 5);
  assert.ok(f.log.indexOf("end b") < f.log.indexOf("end a"), "b ran beside a");
});

test("at most `jobs` steps at once, and serial steps never overlap each other", async () => {
  const steps = Array.from({ length: 12 }, (_, i) => (i % 3 ? [`p${i}`, [3], P] : [`s${i}`, [4]]));
  const f = fake();
  await runSteps(steps, { jobs: 4, run: f.run, print: () => {} });
  assert.ok(f.peak() <= 4, `peak ${f.peak()}`);
  assert.ok(f.peak() > 1, "something ran in parallel");
});

test("an alone step runs with nothing beside it, before the rest", async () => {
  const steps = [["a", [2], P], ["t", [5], A], ["s", [2]], ["b", [2], P]];
  const f = fake();
  const printed = [];
  await runSteps(steps, { jobs: 4, run: f.run, print: (s, r) => printed.push(r.output.toString()) });
  assert.deepEqual(f.log.slice(0, 2), ["start t", "end t"]);
  assert.deepEqual(printed, ["a\n", "t\n", "s\n", "b\n"]);
});

test("jobs 1 runs every step one at a time, in list order", async () => {
  const steps = [["a", [3], P], ["s", [1]], ["b", [1], P]];
  const f = fake();
  await runSteps(steps, { jobs: 1, run: f.run, print: () => {} });
  assert.deepEqual(f.log, ["start a", "end a", "start s", "end s", "start b", "end b"]);
});

test("a failed step is reported, and every step still runs", async () => {
  const steps = [["a", [1, 2], P], ["s", [1, 1]], ["b", [1], P]];
  const f = fake();
  const results = await runSteps(steps, { jobs: 3, run: f.run, print: () => {} });
  assert.deepEqual(results.map((r) => r.status), [2, 1, 0]);
});

test("runStep captures stdout and stderr and the exit status; a missing command fails", async () => {
  const ok = await runStep([process.execPath, ["-e", "console.log('out'); console.error('err'); process.exitCode = 3"]]);
  assert.equal(ok.status, 3);
  assert.match(ok.output.toString(), /out/);
  assert.match(ok.output.toString(), /err/);
  const missing = await runStep(["fin-no-such-command-853", []]);
  assert.equal(missing.status, 1);
  assert.match(missing.output.toString(), /ENOENT/);
});

test("FIN_GATES_JOBS overrides the core count; a bad value is refused", () => {
  assert.equal(jobsFrom({}, 12), 12);
  assert.equal(jobsFrom({ FIN_GATES_JOBS: "1" }, 12), 1);
  assert.equal(jobsFrom({ FIN_GATES_JOBS: "" }, 8), 8);
  for (const bad of ["0", "-2", "1.5", "many"]) assert.throws(() => jobsFrom({ FIN_GATES_JOBS: bad }, 12), /FIN_GATES_JOBS/);
});

test("no step that runs cargo is parallel, and typecheck runs alone", async () => {
  const { readFileSync } = await import("node:fs");
  for (const [cmd, args, opts] of steps) {
    if (!opts?.parallel) continue;
    assert.equal(cmd, "node", `${cmd} ${args.join(" ")} is parallel`);
    const text = readFileSync(new URL(`../${args[0]}`, import.meta.url), "utf8");
    assert.doesNotMatch(text, /"cargo"|cargo-graph\.mjs|generate\.mjs|vitest/, `${args[0]} runs cargo, so it is serial`);
  }
  assert.ok(steps.some(([, , o]) => o?.parallel), "some step is parallel");
  assert.deepEqual(steps.filter(([, , o]) => o?.alone).map(([, a]) => a[0]), ["scripts/check-typecheck.mjs"]);
});

test("the first unfinished step streams live; later steps wait, and order holds", async () => {
  const out = [];
  let release;
  const gate = new Promise((r) => (release = r));
  const run = async ([name], onChunk) => {
    onChunk(Buffer.from(`${name}:1\n`));
    if (name === "slow") await gate;
    else await new Promise((r) => setTimeout(r, 5));
    onChunk(Buffer.from(`${name}:2\n`));
    return { status: 0, output: Buffer.alloc(0) };
  };
  const steps = [["slow", [], P], ["quick", [], P]];
  const done = runSteps(steps, { jobs: 3, run, write: (c) => out.push(c.toString()), print: (s, r) => out.push(r.output.toString()) });
  await new Promise((r) => setTimeout(r, 30));
  assert.deepEqual(out, ["slow:1\n"], "the head step's output is written before it ends; quick's waits");
  release();
  await done;
  assert.equal(out.join(""), "slow:1\nslow:2\nquick:1\nquick:2\n");
});
