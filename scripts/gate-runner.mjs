// The gates' scheduler (test-speed Task 3, #853). A step marked `parallel` (a light read-only
// check: it writes nothing in the tree, at most its own temp dir, and never runs cargo) runs on a
// pool; a step marked `alone` (typecheck: ~4 GB per tsc) runs first with nothing beside it; every
// other step (cargo, and the checks that spawn it) runs one at a time, in list order, on a lane of
// its own beside the pool, so two cargo processes never fight over the cargo lock. Output comes in
// list order, so a run reads as a serial one: the first unfinished step in the list streams live
// (a hung step still shows its progress, and a killed run loses nothing printed so far) and the
// steps after it are buffered until it ends.
import { spawn } from "node:child_process";
import { availableParallelism } from "node:os";

/** How many steps run at once: `FIN_GATES_JOBS` (1 runs every step serially), else the cores. */
export function jobsFrom(env = process.env, cores = availableParallelism()) {
  const raw = env.FIN_GATES_JOBS;
  if (raw === undefined || raw === "") return Math.max(1, cores);
  const n = Number(raw);
  if (!Number.isInteger(n) || n < 1) throw new Error(`FIN_GATES_JOBS must be a positive integer, not ${JSON.stringify(raw)}`);
  return n;
}

/**
 * Runs one step with its stdout and stderr together, in arrival order. Each chunk goes to
 * `onChunk` when one is given (the result's `output` is then empty), else into `output`.
 * Resolves to `{ status, output }`.
 */
export function runStep([cmd, args], onChunk) {
  return new Promise((resolve) => {
    const chunks = [];
    const take = onChunk ?? ((c) => chunks.push(c));
    let settled = false;
    const done = (status, note) => {
      if (settled) return;
      settled = true;
      if (note) take(Buffer.from(note));
      resolve({ status, output: Buffer.concat(chunks) });
    };
    const child = spawn(cmd, args, { stdio: ["ignore", "pipe", "pipe"] });
    child.stdout.on("data", take);
    child.stderr.on("data", take);
    child.on("error", (e) => done(1, `gates: ${cmd}: ${e.message}\n`));
    child.on("close", (code, signal) => done(code ?? 1, signal ? `gates: ${cmd} ended by ${signal}\n` : ""));
  });
}

/**
 * Runs every step, at most `jobs` at once: the `alone` ones first, one at a time with nothing
 * beside them; then the serial steps one after another on one lane and the `parallel` ones on
 * `jobs - 1` workers beside it. With `jobs` 1 every step runs one at a time, in list order.
 * Output keeps list order: chunks of the first unfinished step go to `write` as they come, later
 * steps' chunks wait in a buffer. `print(step, result)` is called for each step in list order once
 * it and every step before it are done, with `result.output` holding what was not yet written.
 * Resolves to the results, in list order.
 */
export async function runSteps(steps, { jobs, run = runStep, print, write = (c) => process.stdout.write(c) }) {
  const results = new Array(steps.length);
  const held = steps.map(() => []);
  let next = 0;
  const sink = (i) => (c) => (i === next ? write(c) : held[i].push(c));
  const exec = async (i) => {
    results[i] = await run(steps[i], sink(i));
    while (next < steps.length && results[next]) {
      const r = results[next];
      print(steps[next], { ...r, output: Buffer.concat([...held[next], r.output ?? Buffer.alloc(0)]) });
      held[next] = [];
      next++;
      if (next < steps.length && !results[next] && held[next].length) {
        for (const c of held[next]) write(c);
        held[next] = [];
      }
    }
  };
  const lane = async (queue) => {
    for (let i = queue.shift(); i !== undefined; i = queue.shift()) await exec(i);
  };
  const all = steps.map((_, i) => i);
  if (jobs <= 1) {
    await lane(all);
    return results;
  }
  const kind = (i) => (steps[i][2]?.alone === true ? "alone" : steps[i][2]?.parallel === true ? "parallel" : "serial");
  await lane(all.filter((i) => kind(i) === "alone"));
  const pooled = all.filter((i) => kind(i) === "parallel");
  const workers = Math.min(jobs - 1, pooled.length);
  await Promise.all([lane(all.filter((i) => kind(i) === "serial")), ...Array.from({ length: workers }, () => lane(pooled))]);
  return results;
}
