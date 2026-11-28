// The real speech tasks' checks discriminate (plan 7H Task 12): a near miss of the oracle must
// fail. Each test runs `pnpm eval check` on a copy of a task in `evals/tasks/` whose oracle is
// changed, through the fake harness against a real `finisherd`, on the cached corpus fixtures.
// Without them (`FIN_MEDIA_FIXTURES` unset or not filled) a test skips with a notice, and fails
// under `FIN_REQUIRE_MEDIA=1` (the media tests' convention).
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, sep } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { runCheck } from "./check.ts";
import { makeRoot, REPO } from "./drive.fixtures.ts";
import type { EvalTask } from "./generated/eval-types.ts";

const roots: string[] = [];
afterAll(() => {
  for (const r of roots) {
    for (const f of existsSync(r) ? readdirSync(r, { recursive: true, encoding: "utf8" }).filter((p) => p.endsWith(`server${sep}server.json`)) : []) {
      try {
        process.kill((JSON.parse(readFileSync(join(r, f), "utf8")) as { pid: number }).pid, "SIGKILL");
      } catch {
        // gone
      }
    }
    rmSync(r, { recursive: true, force: true });
  }
});

const realTask = (id: string): EvalTask => JSON.parse(readFileSync(join(REPO, "evals", "tasks", id, "task.json"), "utf8")) as EvalTask;

/** Whether every fixture of `task` (and its word table) is in the cache at its pinned size. */
function cached(task: EvalTask): boolean {
  const cache = process.env.FIN_MEDIA_FIXTURES;
  if (!cache) return false;
  const items = (JSON.parse(readFileSync(join(REPO, "evals", "fixtures.json"), "utf8")) as { items: Array<{ id: string; file: string; sha256: string; bytes: number }> }).items;
  const refs = [...task.fixtures.map((f) => f.ref), ...(task.words?.fixture ? [task.words.fixture] : [])];
  return refs.every((ref) => {
    const it = items.find((x) => x.id === ref);
    const p = it && join(cache, it.sha256.slice(0, 16), it.file);
    return p !== undefined && existsSync(p) && readFileSync(p).length === it!.bytes;
  });
}

/** A checkout holding the real manifest and `task` (with its reference) under `evals/tasks/`. */
function checkoutOf(task: EvalTask): string {
  const { root, tasksDir } = makeRoot([]);
  roots.push(root);
  rmSync(tasksDir, { recursive: true, force: true });
  cpSync(join(REPO, "evals", "fixtures.json"), join(root, "evals", "fixtures.json"));
  const dir = join(root, "evals", "tasks", task.id);
  mkdirSync(dir, { recursive: true });
  if (task.reference) cpSync(join(REPO, "evals", "tasks", task.id, task.reference), join(dir, task.reference));
  writeFileSync(join(dir, "task.json"), JSON.stringify(task, null, 2));
  return root;
}

const us = (s: string): number => Math.round(Number(s.replace(/s$/, "")) * 1e6);
const sec = (n: number): string => `${(n / 1e6).toFixed(6).replace(/\.?0+$/, "")}s`;

/** `oracle` with the source range `[from, to)` taken out of its `clip insert --in --dur` lines. */
function without(oracle: string[][], from: number, to: number): string[][] {
  return oracle.flatMap((line) => {
    if (line[1] !== "insert") return [line];
    const at = (flag: string) => line.indexOf(flag) + 1;
    const a = us(line[at("--in")]!);
    const b = a + us(line[at("--dur")]!);
    const pieces = [
      [a, Math.min(b, from)],
      [Math.max(a, to), b],
    ].filter(([x, y]) => y! > x!);
    return pieces.map(([x, y]) => line.map((v, i) => (i === at("--in") ? sec(x!) : i === at("--dur") ? sec(y! - x!) : v)));
  });
}

async function check(root: string) {
  const lines: string[] = [];
  const code = await runCheck(["--root", root], { log: (l) => lines.push(l), error: (l) => lines.push(l) });
  return { code, out: lines.join("\n") };
}

/** The kept source time of `oracle`'s `clip insert` lines, in microseconds. */
const keptUs = (oracle: string[][]): number => oracle.filter((l) => l[1] === "insert").reduce((n, l) => n + us(l[l.indexOf("--dur") + 1]!), 0);

const REQUIRE = process.env.FIN_REQUIRE_MEDIA === "1";
/** Whether a test on `task` runs: its fixtures are cached, or `FIN_REQUIRE_MEDIA=1` makes it run (and fail) without them. */
function runs(task: EvalTask): boolean {
  if (cached(task) || REQUIRE) return true;
  process.stderr.write(`notice: skipping ${task.id}'s near-miss test: its fixtures are not in FIN_MEDIA_FIXTURES (fill it with \`pnpm eval fixtures derive <id>\`; FIN_REQUIRE_MEDIA=1 makes this a failure)\n`);
  return false;
}

const fillers = realTask("ami-fillers");

describe("the speech tasks' checks catch a near miss", () => {
  it.runIf(runs(fillers))("ami_fillers_refuses_a_lost_pm_sentence: cutting one 13-word PM sentence with the fillers fails kept-pm", async () => {
    if (!cached(fillers)) throw new Error("FIN_REQUIRE_MEDIA=1 but ami-fillers' fixtures are not all in FIN_MEDIA_FIXTURES");
    // "So we're gonna have like individual work and then a meeting about it" (ES2002a.B, 94.43 s
    // to 97.92 s of the segment): 13 of the project manager's 212 words.
    // Without its reference, so the checks alone judge the mutant (word keep F1 < 1 would fail it anyway).
    const { reference: _ref, ...rest } = fillers;
    const mutant: EvalTask = { ...rest, oracle: without(fillers.oracle, 94_430_000, 97_920_000) };
    // The cut happened: the oracle changed and keeps exactly the sentence's 3.49 s less.
    expect(mutant.oracle).not.toEqual(fillers.oracle);
    expect(keptUs(fillers.oracle) - keptUs(mutant.oracle)).toBe(3_490_000);
    const r = await check(checkoutOf(mutant));
    expect(r.code, r.out).toBe(1);
    expect(r.out).toMatch(/check ami-fillers: FAIL.*kept-pm/s);
  }, 600_000);
});
