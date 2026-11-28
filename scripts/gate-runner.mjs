// The gates' scheduler (test-speed Task 3, #853). A step marked `parallel` (a light read-only
// check: it writes nothing in the tree, at most its own temp dir, and never runs cargo) runs on a
// pool; a step marked `alone` (typecheck: ~4 GB per tsc) runs first with nothing beside it; every
// other step (cargo, and the checks that spawn it) runs one at a time, in list order, on a lane of
// its own beside the pool, so two cargo processes never fight over the cargo lock. Each step's
// output is buffered and printed whole, in list order, so a run reads as a serial one.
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

/** Runs one step with its stdout and stderr captured together, in arrival order: `{ status, output }`. */
export function runStep([cmd, args]) {
  return new Promise((resolve) => {
    const chunks = [];
    let settled = false;
    const done = (status, note) => {
      if (settled) return;
      settled = true;
      if (note) chunks.push(Buffer.from(note));
      resolve({ status, output: Buffer.concat(chunks) });
    };
    const child = spawn(cmd, args, { stdio: ["ignore", "pipe", "pipe"] });
    child.stdout.on("data", (c) => chunks.push(c));
    child.stderr.on("data", (c) => chunks.push(c));
    child.on("error", (e) => done(1, `gates: ${cmd}: ${e.message}\n`));
    child.on("close", (code, signal) => done(code ?? 1, signal ? `gates: ${cmd} ended by ${signal}\n` : ""));
  });
}

/**
 * Runs every step, at most `jobs` at once: the `alone` ones first, one at a time with nothing
 * beside them; then the serial steps one after another on one lane and the `parallel` ones on
 * `jobs - 1` workers beside it. With `jobs` 1 every step runs one at a time, in list order.
 * `print(step, result)` is called for each step in list order, as soon as it and every step
 * before it are done. Resolves to the results, in list order.
 */
export async function runSteps(steps, { jobs, run = runStep, print }) {
  const results = new Array(steps.length);
  let next = 0;
  const exec = async (i) => {
    results[i] = await run(steps[i]);
    while (next < steps.length && results[next]) print(steps[next], results[next++]);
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
