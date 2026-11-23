// The runner's pure parts (plan 7H Task 7): `attempts.jsonl`, `run.json`, setup line labels,
// caption midpoints, the run folder check, the local preset's loopback rule and the fake's scripts.
import { appendFileSync, mkdirSync, mkdtempSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { appendAttempt, keyState, readAttempts, readPlan, writePlan } from "./attempts.ts";
import { FORMAT } from "./drive.fixtures.ts";
import { nullScript, oracleScript } from "./harness/fake.ts";
import { checkLoopback } from "./harness/local.ts";
import { midpoint } from "./inputs.ts";
import { berlinDate, checkRunDir } from "./server.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { parseSetupLine, replayLabels, SetupError } from "./setup.ts";

const dirs: string[] = [];
const tmp = () => {
  const d = mkdtempSync(join(tmpdir(), "fin-eval-units-"));
  dirs.push(d);
  return d;
};
afterAll(() => {
  for (const d of dirs) rmSync(d, { recursive: true, force: true });
});

describe("attempts.jsonl", () => {
  it("keeps each key's latest project and what followed it", () => {
    const file = join(tmp(), "attempts.jsonl");
    const k = "fake:t:1";
    appendAttempt(file, { type: "project", key: k, projectId: "p1" });
    appendAttempt(file, { type: "project", key: k, projectId: "p2" });
    appendAttempt(file, { type: "setup", key: k });
    appendAttempt(file, { type: "started", key: k, sessionId: "s1" });
    appendAttempt(file, { type: "project", key: "fake:u:1", projectId: "p3" });
    const lines = readAttempts(file);
    expect(keyState(lines, k)).toEqual({ projectId: "p2", setupDone: true, sessionId: "s1", scored: false });
    expect(keyState(lines, "fake:u:1")).toEqual({ projectId: "p3", setupDone: false, scored: false });
    expect(keyState(lines, "fake:v:1")).toEqual({ setupDone: false, scored: false });
  });

  it("drops a torn last line and refuses any other bad line", () => {
    const file = join(tmp(), "attempts.jsonl");
    appendAttempt(file, { type: "setup", key: "fake:t:1" });
    appendFileSync(file, '{"type":"scored","ke');
    expect(readAttempts(file)).toEqual([{ type: "setup", key: "fake:t:1" }]);
    appendFileSync(file, '\n{"type":"scored","key":"fake:t:1","text":"x"}\n');
    expect(() => readAttempts(file)).toThrow(/line 2/);
    expect(() => appendAttempt(file, { type: "started", key: "fake:t:1", sessionId: "has space" })).toThrow();
  });

  it("run.json is written once", () => {
    const dir = tmp();
    const plan = { v: 1, runId: "r", date: "2026-11-19", createdAt: 1, clis: ["fake"], tasksDir: dir, tasks: ["t"] } as const;
    writePlan(dir, plan);
    expect(readPlan(dir)).toEqual(plan);
    expect(() => writePlan(dir, plan)).toThrow(/exists already/);
  });
});

describe("setup lines", () => {
  it("takes a leading --label out and leaves a command's own --label", () => {
    expect(parseSetupLine(["--label", "bad", "marker", "add", "--at", "1s", "--label", "m"])).toEqual({ argv: ["marker", "add", "--at", "1s", "--label", "m"], label: "bad" });
    expect(parseSetupLine(["marker", "add", "--label", "m"])).toEqual({ argv: ["marker", "add", "--label", "m"] });
    for (const bad of [["--label"], ["--label", "x"], ["--label", "--x", "view"], ["--label", "", "view"]]) expect(() => parseSetupLine(bad), JSON.stringify(bad)).toThrow(SetupError);
  });

  it("builds one replay per label a matchesReplay check names, none without such a check", () => {
    const checks = [
      { id: "a", required: true, pred: { type: "matchesReplay", without: "bad" } },
      { id: "b", required: false, pred: { type: "matchesReplay", without: "bad" } },
      { id: "c", required: true, pred: { type: "itemCount", kind: "clip", op: "eq", n: 3 } },
    ];
    expect(replayLabels({ checks } as unknown as EvalTask)).toEqual(["bad"]);
    expect(replayLabels({ checks: checks.slice(2) } as unknown as EvalTask)).toEqual([]);
  });
});

describe("caption midpoints", () => {
  it("is start + duration / 2, exact", () => {
    expect(midpoint("0", "1")).toBe("1/2");
    expect(midpoint("1/3", "1/3")).toBe("1/2");
    expect(midpoint("1001/30000", "2")).toBe("31001/30000");
    expect(() => midpoint("1.5", "1")).toThrow(/not a rational/);
  });
});

describe("the run folder", () => {
  it("is under archive/ only, links resolved", () => {
    const root = tmp();
    mkdirSync(join(root, "archive", "evals"), { recursive: true });
    expect(() => checkRunDir(root, join(root, "archive", "evals", "2026-11-19", "r"))).not.toThrow();
    mkdirSync(join(root, "elsewhere"));
    symlinkSync(join(root, "elsewhere"), join(root, "archive", "out"), process.platform === "win32" ? "junction" : "dir");
    for (const bad of [join(root, "r"), join(root, "archive"), join(root, "archive", "..", "r"), join(root, "archive", "out", "r"), tmpdir()]) {
      expect(() => checkRunDir(root, bad), bad).toThrow(expect.objectContaining({ code: "EVAL_RUN_DIR" }));
    }
  });

  it("is dated in Europe/Berlin", () => {
    expect(berlinDate(new Date("2026-11-19T23:30:00Z"))).toBe("2026-11-20");
    expect(berlinDate(new Date("2026-07-01T21:59:00Z"))).toBe("2026-07-01");
  });
});

describe("harnesses", () => {
  it("the local preset stays on this machine", () => {
    for (const ok of ["http://127.0.0.1:1234/v1", "http://localhost:11434/v1", "http://[::1]:8080/v1"]) expect(() => checkLoopback(ok), ok).not.toThrow();
    for (const bad of ["https://example.org/v1", "http://10.0.0.2:1234/v1", "not a url"]) expect(() => checkLoopback(bad), bad).toThrow();
  });

  it("the fake's oracle runs each oracle line as a fin call; null edits nothing", () => {
    const steps = oracleScript(FORMAT, "/bin/fin").turns[0]!;
    expect(steps.filter((s) => "spawn" in (s as object))).toEqual(FORMAT.oracle.map((argv) => ({ spawn: ["/bin/fin", ...argv] })));
    expect(JSON.stringify(steps)).toContain("fin timeline add --name Vertical --resolution 1080x1920");
    expect(JSON.stringify(nullScript(FORMAT))).not.toContain("toolStarted");
  });
});
