// `pnpm eval check` (plan 7H Task 11, Decision 3): the static rules on a task folder, and the
// oracle and null solution through the fake harness against a real `finisherd` (tiny tasks that
// need no media; the real tasks are checked by `pnpm eval check` itself).
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync, mkdirSync } from "node:fs";
import { join, sep } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { catchesProblems, runCheck, taskProblems } from "./check.ts";
import { FIN_EVAL, FORMAT, makeRoot } from "./drive.fixtures.ts";
import { MET_NEEDS } from "./drive.ts";
import type { EvalTask } from "./generated/eval-types.ts";

const roots: string[] = [];
afterAll(() => {
  for (const r of roots) {
    // A server a failed run left behind: stop it by its pid.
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

/** A checkout whose `evals/tasks` holds `tasks` (the fixture gate reads that folder). */
function checkout(tasks: readonly EvalTask[]): { root: string; dir: (id: string) => string } {
  const { root, tasksDir } = makeRoot([]);
  roots.push(root);
  rmSync(tasksDir, { recursive: true, force: true });
  for (const t of tasks) {
    mkdirSync(join(root, "evals", "tasks", t.id), { recursive: true });
    writeFileSync(join(root, "evals", "tasks", t.id, "task.json"), JSON.stringify(t, null, 2));
  }
  return { root, dir: (id) => join(root, "evals", "tasks", id) };
}

async function check(root: string, ...args: string[]) {
  const lines: string[] = [];
  const errors: string[] = [];
  const code = await runCheck([...args, "--root", root], { log: (l) => lines.push(l), error: (l) => errors.push(l) });
  return { code, out: lines.join("\n"), err: errors.join("\n") };
}

describe("the static rules", () => {
  it("reference_outside_fixture_refused: a reference must be a file in the task's own folder", () => {
    const { root, dir } = checkout([{ ...FORMAT, reference: "../escape.json" }]);
    // The file exists, so `fin-eval check-task` alone would take it.
    writeFileSync(join(root, "evals", "tasks", "escape.json"), JSON.stringify({ keep: [] }));
    expect(taskProblems(dir(FORMAT.id), FIN_EVAL).problems.join("\n")).toMatch(/reference .*outside the task's folder/);
    const inside = checkout([{ ...FORMAT, reference: "reference.json" }]);
    writeFileSync(join(inside.dir(FORMAT.id), "reference.json"), JSON.stringify({ keep: [{ asset: "a1", ranges: [[0, 1_000_000]] }] }));
    expect(taskProblems(inside.dir(FORMAT.id), FIN_EVAL).problems).toEqual([]);
  });

  it("unknown_needs_refused: a need the harness does not know would skip the task forever", () => {
    const { dir } = checkout([{ ...FORMAT, needs: ["8c"] }]);
    expect(taskProblems(dir(FORMAT.id), FIN_EVAL).problems.join("\n")).toMatch(/unknown need "8c" \(known: 8C, speakerLabels\)/);
    const known = checkout([{ ...FORMAT, needs: ["8C"] }]);
    expect(taskProblems(known.dir(FORMAT.id), FIN_EVAL).problems).toEqual([]);
    // Known but not met (speaker detection is not built): the task is skipped, never refused.
    const speakers = checkout([{ ...FORMAT, needs: ["8C", "speakerLabels"] }]);
    expect(taskProblems(speakers.dir(FORMAT.id), FIN_EVAL).problems).toEqual([]);
    expect(MET_NEEDS.has("speakerLabels")).toBe(false);
  });

  it("unknown_font_refused: a task font must be an entry of the built-in font catalog", () => {
    const { dir } = checkout([{ ...FORMAT, fonts: ["no-such-font"] }]);
    expect(taskProblems(dir(FORMAT.id), FIN_EVAL).problems.join("\n")).toMatch(/no font catalog entry no-such-font/);
    const known = checkout([{ ...FORMAT, fonts: ["inter"] }]);
    expect(taskProblems(known.dir(FORMAT.id), FIN_EVAL).problems).toEqual([]);
  });

  it("catches_is_unique: no two tasks name the same failure mode", () => {
    const got = catchesProblems([
      { id: "a", catches: "Undoing  the wrong edit." },
      { id: "b", catches: "undoing the wrong edit" },
      { id: "c", catches: "something else" },
    ]);
    expect(got.get("a")?.join()).toMatch(/same failure mode as b/);
    expect(got.get("b")?.join()).toMatch(/same failure mode as a/);
    expect(got.has("c")).toBe(false);
  });

  it("a task fin-eval refuses, or a bad generated media kind, is a problem", () => {
    const { dir } = checkout([{ ...FORMAT, setup: [["--generate", "mov:3", "media/a.mov"]] }]);
    expect(taskProblems(dir(FORMAT.id), FIN_EVAL).problems.join("\n")).toMatch(/setup line 1: no generated media kind "mov:3"/);
    const bad = checkout([{ ...FORMAT, catches: " " }]);
    expect(taskProblems(bad.dir(FORMAT.id), FIN_EVAL).problems.join("\n")).toMatch(/fin-eval check-task.*catches/s);
  });

  it("a static problem fails the check before any server starts", async () => {
    const { root } = checkout([{ ...FORMAT, needs: ["nope"] }]);
    const r = await check(root);
    expect(r.code).toBe(1);
    expect(r.out).toMatch(/tiny-format: FAIL/);
    expect(existsSync(join(root, "archive", "evals"))).toBe(false);
  });
});

describe("the arguments", () => {
  it.each([["--task", "-x"], ["--task", "--bogus"], ["--root", "-x"]])("%s %s: any `-`-prefixed value is refused (#587)", async (a, v) => {
    const errors: string[] = [];
    expect(await runCheck([a, v], { log: () => {}, error: (l) => errors.push(l) })).toBe(2);
    expect(errors.join("\n")).toContain(`${a} needs a value`);
  });
});

describe("the oracle and the null solution, on the fake harness", () => {
  it("oracle_must_pass and null_must_fail: a sound task passes; a task whose oracle fails, or whose null passes, is refused", async () => {
    const noOracle: EvalTask = { ...FORMAT, id: "tiny-no-oracle", catches: "an oracle that does nothing", oracle: [] };
    const nullPasses: EvalTask = {
      ...FORMAT,
      id: "tiny-null-passes",
      catches: "a check nothing can fail",
      checks: [{ id: "nothing-else", required: true, pred: { type: "unchangedExcept", kinds: ["timelineAdded"] } }],
    };
    const { root } = checkout([FORMAT, noOracle, nullPasses]);
    const r = await check(root);
    expect(r.code, r.out + r.err).toBe(1);
    expect(r.out).toMatch(/tiny-format: ok \(oracle passes; the null solution fails format: .+\)/);
    expect(r.out).toMatch(/tiny-no-oracle: FAIL: the oracle must pass every required check: format: no timeline was added since setup/);
    expect(r.out).toMatch(/tiny-null-passes: FAIL: the null solution must fail a required check, but all passed/);
    expect(r.out).toMatch(/check: 1 ok, 2 failed/);
    // Only the named task: the others are not run.
    const one = await check(root, "--task", FORMAT.id);
    expect(one.code, one.out + one.err).toBe(0);
    expect(one.out).not.toMatch(/tiny-no-oracle/);
  }, 240_000);
});

describe("the replay of a matchesReplay task", () => {
  it("a labelled line that allocates ids is a task error, not infra", async () => {
    // The left-out `track add` takes t3, so the next line's track is t4 in the key's project and t3 in the replay.
    const shift: EvalTask = {
      ...FORMAT,
      id: "tiny-replay-shift",
      catches: "a left-out line that allocates ids",
      setup: [
        ["--label", "bad", "track", "add", "--kind", "audio"],
        ["track", "add", "--kind", "audio"],
      ],
      checks: [{ id: "replay", required: true, pred: { type: "matchesReplay", without: "bad" } }],
      oracle: [],
    };
    const { root } = checkout([shift]);
    const r = await check(root);
    expect(r.code, r.out + r.err).toBe(1);
    expect(r.out).toMatch(/tiny-replay-shift: FAIL: the fake run stopped: .*replay without bad: .*t4.* allocate/);
    expect(r.out).not.toMatch(/infra/);
  }, 240_000);

  it("a later line that needs the left-out line is a task error, not infra", async () => {
    // `track set t3_<tag>` renames the track the left-out `track add` made: the replay has no t3.
    const needs: EvalTask = {
      ...FORMAT,
      id: "tiny-replay-needs",
      catches: "a later line that needs the left-out one",
      setup: [
        ["--label", "bad", "track", "add", "--kind", "audio"],
        ["track", "set", "t3_<tag>", "name", "Renamed"],
      ],
      checks: [{ id: "replay", required: true, pred: { type: "matchesReplay", without: "bad" } }],
      oracle: [],
    };
    const { root } = checkout([needs]);
    const r = await check(root);
    expect(r.code, r.out + r.err).toBe(1);
    expect(r.out).toMatch(/tiny-replay-needs: FAIL: the fake run stopped: .*replay without bad: setup line 2 .*needs the left-out line/);
    expect(r.out).not.toMatch(/infra/);
  }, 240_000);

  it("a replay mints under its own tag and is retagged to the key's before the comparison", async () => {
    // Without the retag, the key's t3_<tag> would be missing from the replay (its own tag).
    const tagged: EvalTask = {
      ...FORMAT,
      id: "tiny-replay-tagged",
      catches: "a rename taken back on a tagged project",
      setup: [
        ["track", "add", "--kind", "audio"],
        ["track", "set", "t3_<tag>", "name", "Music"],
        ["--label", "bad", "track", "set", "t1", "name", "Wrong"],
      ],
      checks: [{ id: "replay", required: true, pred: { type: "matchesReplay", without: "bad" } }],
      oracle: [["track", "set", "t1", "name", "V1"]],
    };
    const { root } = checkout([tagged]);
    const r = await check(root);
    expect(r.code, r.out + r.err).toBe(0);
    expect(r.out).toMatch(/tiny-replay-tagged: ok \(oracle passes; the null solution fails replay: /);
    const keys = readdirSync(root, { recursive: true, encoding: "utf8" }).filter((p) => p.endsWith(`fake-tiny-replay-tagged-1${sep}replays.json`));
    const replays = readFileSync(join(root, keys[0]!), "utf8");
    const task = JSON.parse(readFileSync(join(root, keys[0]!, "..", "task.json"), "utf8")) as EvalTask;
    const tag = /^t3_([a-z0-9]+)$/.exec(task.setup[1]![2]!)![1]!;
    expect(replays).toContain(`"t3_${tag}"`);
    expect(readFileSync(join(root, "evals", "tasks", "tiny-replay-tagged", "task.json"), "utf8")).toContain("t3_<tag>"); // untouched
  }, 240_000);

  it("a label named __proto__ is kept", async () => {
    const proto: EvalTask = {
      ...FORMAT,
      id: "tiny-replay-proto",
      catches: "a wrong rename taken back",
      setup: [["--label", "__proto__", "track", "set", "t1", "name", "Wrong"]],
      checks: [{ id: "replay", required: true, pred: { type: "matchesReplay", without: "__proto__" } }],
      oracle: [["track", "set", "t1", "name", "V1"]],
    };
    const { root } = checkout([proto]);
    const r = await check(root);
    expect(r.code, r.out + r.err).toBe(0);
    expect(r.out).toMatch(/tiny-replay-proto: ok \(oracle passes; the null solution fails replay: .*track changed/);
    // Each replay ran in a folder of its own, removed after: none is left beside the key projects.
    const left = readdirSync(root, { recursive: true, encoding: "utf8" }).filter((p) => /-replay-[^/-]{6}$/.test(p)); // mkdtemp's `<project>-replay-XXXXXX`
    expect(left).toEqual([]);
  }, 240_000);
});
