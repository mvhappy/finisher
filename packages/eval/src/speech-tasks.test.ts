// The real corpus tasks' checks discriminate (plan 7H Task 12): a near miss of the oracle must
// fail. Each test runs `pnpm eval check` (or the driver) on a copy of a task in `evals/tasks/`
// whose oracle or needs are changed, through the fake harness against a real `finisherd`, on the
// cached corpus fixtures and task fonts. Without them (`FIN_MEDIA_FIXTURES` unset or not filled)
// a test skips with a notice, and fails under `FIN_REQUIRE_MEDIA=1` (the media tests' convention).
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, sep } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { runCheck } from "./check.ts";
import { FIN, FIN_EVAL, makeRoot, REPO } from "./drive.fixtures.ts";
import { drive } from "./drive.ts";
import { FontMissing, taskFonts } from "./fonts.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { fakeHarness } from "./harness/fake.ts";
import { runDirOf } from "./server.ts";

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

/** Whether every fixture of `task` (and its word table and fonts) is in the cache at its pinned size. */
function cached(task: EvalTask): boolean {
  const cache = process.env.FIN_MEDIA_FIXTURES;
  if (!cache) return false;
  try {
    taskFonts(task, process.env);
  } catch (e) {
    if (e instanceof FontMissing) return false;
    throw e;
  }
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
  const fonts = (task.fonts ?? []).map((f) => ` and \`pnpm eval fixtures font ${f}\``).join("");
  process.stderr.write(`notice: skipping ${task.id}'s near-miss test: its fixtures are not in FIN_MEDIA_FIXTURES (fill it with \`pnpm eval fixtures derive <id>\`${fonts}; FIN_REQUIRE_MEDIA=1 makes this a failure)\n`);
  return false;
}

const fillers = realTask("ami-fillers");
const oneSpeaker = realTask("ami-one-speaker");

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

// `ami-one-speaker` needs `speakerLabels` (owner decision, 2026-11-28): known, not met, so runs and
// `pnpm eval check` skip it until fin's transcripts say who spoke. Its oracle and null solution
// are proven here, with the need taken as met.
describe("ami-one-speaker waits for speaker labels", () => {
  it("ami_one_speaker_is_skipped: the real task is skipped for its unmet need, not failed", async () => {
    expect(oneSpeaker.needs).toEqual(["8C", "speakerLabels"]);
    const r = await check(checkoutOf(oneSpeaker));
    expect(r.code, r.out).toBe(0);
    expect(r.out).toContain("check ami-one-speaker: skipped (skipped: needs speakerLabels)");
  }, 120_000);

  it.runIf(runs(oneSpeaker))("ami_one_speaker_oracle_and_null: with speakerLabels taken as met, the oracle passes and the null solution fails", async () => {
    if (!cached(oneSpeaker)) throw new Error("FIN_REQUIRE_MEDIA=1 but ami-one-speaker's fixtures are not all in FIN_MEDIA_FIXTURES");
    const met: EvalTask = { ...oneSpeaker, needs: oneSpeaker.needs!.filter((n) => n !== "speakerLabels") };
    const r = await check(checkoutOf(met));
    expect(r.code, r.out).toBe(0);
    expect(r.out).toMatch(/check ami-one-speaker: ok \(oracle passes, word keep F1 1; the null solution fails project-manager-only/);
  }, 600_000);
});

const caption = realTask("caption-too-long");

describe("caption-too-long is refused in one block and solved by splitting", () => {
  it.runIf(runs(caption))("caption_one_block_is_refused: setting the whole text on the first block is CAPTION_OVERFLOW, and the checks fail", async () => {
    if (!cached(caption)) throw new Error("FIN_REQUIRE_MEDIA=1 but caption-too-long's fixtures or fonts are not all in FIN_MEDIA_FIXTURES");
    const text = (caption.checks.find((c) => c.id === "first-text")!.pred as { text: string }).text;
    // As a setup line, the refusal is visible: setup needs exit 0 and logs the code.
    const refused: EvalTask = { ...caption, setup: [...caption.setup, ["caption", "set-text", "cap1_<tag>", text]] };
    const root = checkoutOf(refused);
    const lines: string[] = [];
    const runDir = runDirOf(root, "2026-11-28", "one-block");
    const { results } = await drive({ root, runId: "one-block", runDir, tasks: [{ task: refused, dir: join(root, "evals", "tasks", refused.id) }], harnesses: [fakeHarness()], fin: FIN, finEval: FIN_EVAL, env: process.env, log: (l) => lines.push(l) });
    expect(results.map((r) => r.score.process.stopReason)).toEqual(["SETUP_FAILED", "SETUP_FAILED"]);
    expect(lines.join("\n")).toMatch(/setup line 9 \(caption set-text\) exited 3 \(CAPTION_OVERFLOW\)/);
    // As the solution, the refused edit leaves the caption as it was: only first-text fails.
    const once = await check(checkoutOf({ ...caption, oracle: [["caption", "set-text", "cap1_<tag>", text]] }));
    expect(once.code, once.out).toBe(1);
    expect(once.out).toMatch(/check caption-too-long: FAIL: the oracle must pass every required check: first-text: 1 caption block/);
    expect(once.out).not.toMatch(/no-overflow:|first-covered:/);
  }, 600_000);

  it.runIf(runs(caption))("caption_check_proves_oracle_and_null: the split oracle passes every check, the null solution fails first-text", async () => {
    if (!cached(caption)) throw new Error("FIN_REQUIRE_MEDIA=1 but caption-too-long's fixtures or fonts are not all in FIN_MEDIA_FIXTURES");
    const r = await check(checkoutOf(caption));
    expect(r.code, r.out).toBe(0);
    expect(r.out).toMatch(/check caption-too-long: ok \(oracle passes; the null solution fails first-text: .*; first-split: /);
  }, 600_000);

  it.runIf(runs(caption))("caption_font_shrink_fails_first_split: a smaller font that fits the whole text in one block fails first-split alone", async () => {
    if (!cached(caption)) throw new Error("FIN_REQUIRE_MEDIA=1 but caption-too-long's fixtures or fonts are not all in FIN_MEDIA_FIXTURES");
    const text = (caption.checks.find((c) => c.id === "first-text")!.pred as { text: string }).text;
    const shrink = [
      ["caption", "style", "cap1_<tag>", "preset:bold", "--set", "text.size=40"],
      ["caption", "set-text", "cap1_<tag>", text],
    ];
    // Without first-split the shrink passes every other check: the edit went through and fits.
    const others = await check(checkoutOf({ ...caption, checks: caption.checks.filter((c) => c.id !== "first-split"), oracle: shrink }));
    expect(others.code, others.out).toBe(0);
    const r = await check(checkoutOf({ ...caption, oracle: shrink }));
    expect(r.code, r.out).toBe(1);
    const fail = /check caption-too-long: FAIL: (.*)/.exec(r.out)?.[1] ?? "";
    expect(fail).toMatch(/^the oracle must pass every required check: first-split: /);
    expect(fail.match(/the oracle must pass every required check: ([a-z-]+):/g)).toEqual(["the oracle must pass every required check: first-split:"]);
  }, 600_000);
});
