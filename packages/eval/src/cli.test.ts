import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { writePlan } from "./attempts.ts";
import { catchesOf, main } from "./cli.ts";
import { appendResult, ResultError } from "./results.ts";
import { resultOf, runA, runB, skippedOf } from "./report.fixtures.ts";

const CLI = fileURLToPath(new URL("./cli.ts", import.meta.url));
const run = (...args: string[]) => spawnSync(process.execPath, [CLI, ...args], { encoding: "utf8" });

const COMMANDS = ["plan", "run", "resume", "report", "check", "fixtures", "clean"];
const STUBS: string[] = [];

describe("pnpm eval", () => {
  it("eval_cli_prints_usage", () => {
    for (const args of [[], ["--help"], ["help"]]) {
      const r = run(...args);
      expect(r.status, `${args.join(" ")}: ${r.stderr}`).toBe(0);
      expect(r.stdout).toMatch(/^usage: pnpm eval /);
      for (const c of COMMANDS) expect(r.stdout).toContain(c);
    }
  });

  it("an unknown command is a usage error", () => {
    const r = run("frobnicate");
    expect(r.status).toBe(2);
    expect(r.stderr).toContain("unknown command `frobnicate`");
    expect(r.stderr).toContain("usage: pnpm eval ");
  });

  it("commands not built yet exit non-zero and say which task builds them", () => {
    for (const c of STUBS) {
      const r = run(c);
      expect(r.status, c).toBe(1);
      expect(r.stderr).toMatch(new RegExp(`eval ${c}: not implemented yet \\(plan 7H Task \\d+\\)`));
    }
  });
});

describe("pnpm eval run and resume", () => {
  it("refuse bad options as usage errors", () => {
    for (const [args, want] of [
      [["run"], "name at least one --cli"],
      [["run", "--cli", "claude:"], "claude:<model>"],
      [["run", "--cli", "claude:bad model"], "is not a model name"],
      [["run", "--cli", "fake", "--model", "sonnet"], "--model names the model of one bare --cli claude or --cli codex"],
      [["run", "--cli", "codex:"], "codex:<model>"],
      [["run", "--cli", "claude", "--cli", "codex", "--model", "m"], "--model names the model of one bare --cli"],
      [["run", "--cli", "local"], "local:<model>"],
      [["run", "--cli", "fake:maybe"], "oracle or null"],
      // The variant is checked before a run starts, not by each session's INVALID_REQUEST (#581).
      [["run", "--cli", "local:bad model"], "--cli local:bad model: variant"],
      [["plan", "--cli", "local:bad model"], "--cli local:bad model: variant"],
      [["run", "--cli", `local:${"m".repeat(300)}`], "eval tag"],
      // `nowhere/fin` does not exist: the variant check runs before any binary is looked for.
      // `builtin:` and 240 characters fit the tag's 256; with `+fin=<12 hex>` they do not.
      [["run", "--cli", `local:${"m".repeat(240)}`, "--fin", "nowhere/fin"], "+fin="],
      [["plan", "--cli", `local:${"m".repeat(240)}`, "--fin", "nowhere/fin"], "+fin="],
      [["run", "--cli", "fake", "--frob"], "unknown option --frob"],
      // Any `-`-prefixed token is refused as an option's value, as `report` refuses it (#587).
      [["run", "--cli", "-x"], "--cli needs a value"],
      [["plan", "--cli", "fake", "--root", "-x"], "--root needs a value"],
      [["resume", "r1", "--root", "--bogus"], "--root needs a value"],
      [["run", "--cli", "fake", "--repeat", "r1"], "not built yet"],
      [["resume"], "name one run id"],
      [["clean"], "name one run id"],
    ] as const) {
      const r = run(...args);
      expect(r.status, `${args.join(" ")}: ${r.stderr}`).toBe(2);
      expect(r.stderr).toContain(want);
    }
  });

  it("resume refuses a run whose variant cannot run, without the usage", () => {
    const root = mkdtempSync(join(tmpdir(), "eval-cli-resume-"));
    try {
      writePlan(join(root, "archive/evals/2026-11-24/r1"), { v: 1, runId: "r1", date: "2026-11-24", createdAt: 0, clis: ["local:bad model"], tasksDir: "evals/tasks", tasks: [] });
      const r = run("resume", "r1", "--root", root);
      expect(r.status, r.stderr).toBe(1);
      expect(r.stderr).toContain("run r1's variant");
      expect(r.stderr).toContain("start a new run");
      expect(r.stderr).not.toContain("--cli");
      expect(r.stderr).not.toContain("usage:");
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("resume names a run that does not exist", () => {
    const root = mkdtempSync(join(tmpdir(), "eval-cli-resume-"));
    try {
      const r = run("resume", "nope", "--root", root);
      expect(r.status).toBe(1);
      expect(r.stderr).toContain("no run nope");
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("pnpm eval report", () => {
  let root: string;
  const out = () => {
    const lines: string[] = [];
    const errs: string[] = [];
    return { log: (s: string) => lines.push(s), error: (s: string) => errs.push(s), lines, errs };
  };
  const put = (date: string, runId: string, results: ReturnType<typeof runB>) => {
    const file = join(root, "archive/evals", date, runId, "runs.jsonl");
    for (const r of results) appendResult(file, r);
    return join(root, "archive/evals", date, runId);
  };
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), "eval-cli-"));
  });
  afterEach(() => rmSync(root, { recursive: true, force: true }));

  it("writes summary.md beside runs.jsonl", () => {
    const dir = put("2026-11-18", "run-b", runB());
    const o = out();
    expect(main(["report", "run-b"], o, { root }), o.errs.join("\n")).toBe(0);
    const md = readFileSync(join(dir, "summary.md"), "utf8");
    expect(md).toMatch(/^# Eval report run-b\n/);
    expect(md).not.toContain("Against:");
    expect(o.lines.join("\n")).toContain("summary.md");
  });

  it("--against adds the earlier run's column; catches come from evals/tasks/<id>/task.json", () => {
    const dir = put("2026-11-18", "run-b", runB());
    put("2026-11-17", "run-a", runA());
    mkdirSync(join(root, "evals/tasks/crossfade-all"), { recursive: true });
    writeFileSync(join(root, "evals/tasks/crossfade-all/task.json"), JSON.stringify({ catches: "Applying one op to every match." }));
    const o = out();
    expect(main(["report", "run-b", "--against", "run-a"], o, { root }), o.errs.join("\n")).toBe(0);
    const md = readFileSync(join(dir, "summary.md"), "utf8");
    expect(md).toContain("Earlier (run-a)");
    expect(md).toContain("pass → broke");
    expect(md).toContain("Catches: Applying one op to every match.");
  });

  it("--root names the checkout, as the other commands take it", () => {
    const dir = put("2026-11-18", "run-b", runB());
    put("2026-11-17", "run-a", runA());
    mkdirSync(join(root, "evals/tasks/crossfade-all"), { recursive: true });
    writeFileSync(join(root, "evals/tasks/crossfade-all/task.json"), JSON.stringify({ catches: "Applying one op to every match." }));
    const elsewhere = mkdtempSync(join(tmpdir(), "eval-cli-other-"));
    try {
      const o = out();
      // The context's checkout has no such run: `--root` wins over it.
      expect(main(["report", "--root", root, "run-b", "--against", "run-a"], o, { root: elsewhere }), o.errs.join("\n")).toBe(0);
      const md = readFileSync(join(dir, "summary.md"), "utf8");
      expect(md).toContain("Earlier (run-a)");
      expect(md).toContain("Catches: Applying one op to every match.");
      const bare = out();
      expect(main(["report", "run-b", "--root"], bare, { root: elsewhere })).toBe(1);
      expect(bare.errs.join("\n")).toContain("--root needs a checkout");
      expect(bare.errs.join("\n")).toContain("[--root <checkout>]");
      // An option is not a value: `--root --bogus` or `--root -x` (and `--against`'s) is refused, not a path.
      for (const [args, msg] of [
        [["report", "run-b", "--root", "--bogus"], "--root needs a checkout"],
        [["report", "--root", root, "run-b", "--against", "--bogus"], "--against needs a run id"],
        // A single-dash value is an option too, never a path or a run id.
        [["report", "run-b", "--root", "-x"], "--root needs a checkout"],
        [["report", "--root", root, "run-b", "--against", "-x"], "--against needs a run id"],
      ] as const) {
        const o2 = out();
        expect(main([...args], o2, { root: elsewhere }), args.join(" ")).toBe(1);
        expect(o2.errs.join("\n")).toContain(msg);
      }
    } finally {
      rmSync(elsewhere, { recursive: true, force: true });
    }
  });

  it("a missing run, a bad id or no id is an error, nothing is written", () => {
    const dir = put("2026-11-18", "run-b", [resultOf({ cli: "claude", task: "t" })]);
    for (const args of [["report", "nope"], ["report", "../x"], ["report"], ["report", "run-b", "--against", "nope"], ["report", "run-b", "--against"], ["report", "run-b", "--bogus"]]) {
      const o = out();
      expect(main(args, o, { root }), args.join(" ")).not.toBe(0);
      expect(o.errs.join("\n")).toMatch(/eval report/);
    }
    expect(existsSync(join(dir, "summary.md"))).toBe(false);
  });

  it("a run with no results reports nothing to report", () => {
    mkdirSync(join(root, "archive/evals/2026-11-18/run-b"), { recursive: true });
    const o = out();
    expect(main(["report", "run-b"], o, { root })).toBe(1);
    expect(o.errs.join("\n")).toMatch(/no results/);
  });

  it("reports a skipped-only run", () => {
    const dir = put("2026-11-18", "run-s", [skippedOf("fake", "libri-keep-passage", "needs 8C")]);
    const o = out();
    expect(main(["report", "run-s"], o, { root })).toBe(0);
    expect(readFileSync(join(dir, "summary.md"), "utf8")).toContain("- libri-keep-passage: needs 8C");
  });
});

describe("catchesOf", () => {
  it("refuses a task id that is not a plain id before joining it into a path", () => {
    const root = mkdtempSync(join(tmpdir(), "eval-catches-"));
    try {
      mkdirSync(join(root, "evals/tasks/ok-task"), { recursive: true });
      writeFileSync(join(root, "evals/tasks/ok-task/task.json"), JSON.stringify({ catches: "fine" }));
      // A file a traversal would reach.
      writeFileSync(join(root, "task.json"), JSON.stringify({ catches: "planted-secret" }));
      expect(catchesOf(root, ["ok-task"])).toEqual({ "ok-task": "fine" });
      for (const id of ["../..", "..", "../../x", "a/b", "A", "", "x".repeat(65), "a b"]) {
        expect(() => catchesOf(root, [id]), JSON.stringify(id)).toThrowError(ResultError);
      }
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("pnpm eval fixtures", () => {
  it("delegates to scripts/fixture-cache.mjs and passes its exit code and messages through", () => {
    const root = mkdtempSync(join(tmpdir(), "eval-fixtures-"));
    try {
      mkdirSync(join(root, "evals"), { recursive: true });
      writeFileSync(join(root, "evals/fixtures.json"), JSON.stringify({ v: 1, items: [] }));
      const lines: string[] = [];
      const errs: string[] = [];
      const code = main(["fixtures", "path", "nosuch", "--root", root, "--cache", join(root, "archive/cache")], { log: (s) => lines.push(s), error: (s) => errs.push(s) });
      expect(code).toBe(1);
      expect(errs.join("\n")).toMatch(/no item nosuch/);
      const usage = main(["fixtures"], { log: (s) => lines.push(s), error: (s) => errs.push(s) });
      expect(usage).toBe(2);
      expect(errs.join("\n")).toMatch(/usage: pnpm eval fixtures fetch\|derive\|path <id>/);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});
