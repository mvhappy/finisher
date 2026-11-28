// The real speech tasks' checks discriminate (plan 7H Task 12): a near miss of the oracle must
// fail. Each test runs `pnpm eval check` on a copy of a task in `evals/tasks/` whose oracle is
// changed, through the fake harness against a real `finisherd`, on the cached corpus fixtures;
// without them (`FIN_MEDIA_FIXTURES` unset or not filled) it is skipped.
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

const fillers = realTask("ami-fillers");

describe("the speech tasks' checks catch a near miss", () => {
  it.skipIf(!cached(fillers))("ami_fillers_refuses_a_lost_pm_sentence: cutting one 13-word PM sentence with the fillers fails kept-pm", async () => {
    // "So we're gonna have like individual work and then a meeting about it" (ES2002a.B, 94.43 s
    // to 97.92 s of the segment): 13 of the project manager's 212 words.
    // Without its reference, so the checks alone judge the mutant (word keep F1 < 1 would fail it anyway).
    const { reference: _ref, ...rest } = fillers;
    const mutant: EvalTask = { ...rest, oracle: without(fillers.oracle, 94_430_000, 97_920_000) };
    expect(mutant.oracle.length).toBeGreaterThan(fillers.oracle.length - 1);
    const r = await check(checkoutOf(mutant));
    expect(r.code, r.out).toBe(1);
    expect(r.out).toMatch(/check ami-fillers: FAIL.*kept-pm/s);
  }, 600_000);
});
