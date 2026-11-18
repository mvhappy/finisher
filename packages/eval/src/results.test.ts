// `runs.jsonl` (plan 7H Decision 11): append-only, one result per line, keyed (cli, task, attempt).
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { appendResult, findRunDir, readResults, resultKey, ResultError } from "./results.ts";
import { recordFor, resultOf, skippedOf } from "./report.fixtures.ts";

let dir: string;
let file: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "eval-results-"));
  file = join(dir, "runs.jsonl");
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

describe("runs.jsonl", () => {
  it("results_append_only_and_keyed", () => {
    const a = resultOf({ cli: "claude", task: "t1" });
    const b = resultOf({ cli: "codex", task: "t1" });
    appendResult(file, a);
    const first = readFileSync(file, "utf8");
    appendResult(file, b);
    // Append-only: the earlier bytes are untouched and each result is one line.
    expect(readFileSync(file, "utf8").startsWith(first)).toBe(true);
    expect(readFileSync(file, "utf8").trimEnd().split("\n")).toHaveLength(2);
    expect(readResults(file).map((r) => r.key)).toEqual(["claude:t1:1", "codex:t1:1"]);
    expect(resultKey("claude", "t1", 1)).toBe("claude:t1:1");
    // A key is written once: the same (cli, task, attempt) again is refused, and nothing is written.
    const before = readFileSync(file, "utf8");
    expect(() => appendResult(file, { ...a, variant: "claudeCode:other" })).toThrowError(ResultError);
    try {
      appendResult(file, a);
    } catch (e) {
      expect((e as ResultError).code).toBe("EVAL_RESULT_DUPLICATE");
    }
    expect(readFileSync(file, "utf8")).toBe(before);
    // A second attempt is a new key; so is the same task on another CLI.
    appendResult(file, resultOf({ cli: "claude", task: "t1", attempt: 2 }));
    expect(readResults(file)).toHaveLength(3);
  });

  it("refuses an entry whose key is not its own fields, or whose score is another task's", () => {
    const a = resultOf({ cli: "claude", task: "t1" });
    expect(() => appendResult(file, { ...a, key: "claude:t2:1" })).toThrowError(/key/);
    expect(() => appendResult(file, { ...a, task: "t2", key: resultKey("claude", "t2", 1) })).toThrowError(/score/);
    expect(() => appendResult(file, { ...a, attempt: 0, key: resultKey("claude", "t1", 0) })).toThrowError(/attempt/);
  });

  it("a skipped result has no record; any other has one", () => {
    appendResult(file, skippedOf("claude", "t9", "needs 8C"));
    expect(() => appendResult(file, { ...resultOf({ cli: "claude", task: "t1" }), record: null })).toThrowError(/record/);
    expect(() => appendResult(file, { ...skippedOf("codex", "t9", "needs 8C"), record: recordFor({ cli: "codex", task: "t9" }) })).toThrowError(/record/);
    expect(() => appendResult(file, { ...skippedOf("codex", "t9", "needs 8C"), reason: undefined })).toThrowError(/reason/);
  });

  it("refuses a record that carries any field a record does not have (content)", () => {
    const a = resultOf({ cli: "claude", task: "t1" });
    const rec = recordFor({ cli: "claude", task: "t1" }) as unknown as { nodes: unknown[] };
    rec.nodes.push({ seq: 1, kind: "toolCall", text: "planted-secret" });
    expect(() => appendResult(file, { ...a, record: rec as never })).toThrowError(/record/);
    const top = { ...recordFor({ cli: "claude", task: "t1" }), prompt: "planted-secret" };
    expect(() => appendResult(file, { ...a, record: top as never })).toThrowError(/record/);
    expect(() => appendResult(file, { ...a, reason: "planted secret\nsecond line" })).toThrowError(/reason/);
    expect(() => readFileSync(file)).toThrow(); // nothing was written
  });

  it("stores a check's reason without the text it quotes", () => {
    appendResult(file, resultOf({ cli: "claude", task: "t1", failed: { text: 'g1 reads "Hola\\"x", want "Hello"' } }));
    const reason = readResults(file)[0]!.score.checks[1]!.reason;
    expect(reason).toBe('g1 reads "…(7 chars)", want "…(5 chars)"');
    expect(readFileSync(file, "utf8")).not.toContain("Hola");
  });

  it("reads a torn last line as an error rather than dropping it silently", () => {
    appendResult(file, resultOf({ cli: "claude", task: "t1" }));
    writeFileSync(file, `${readFileSync(file, "utf8")}{"key":`, "utf8");
    expect(() => readResults(file)).toThrowError(/line 2/);
  });

  it("findRunDir finds archive/evals/<date>/<runId> and refuses a name that is a path", () => {
    mkdirSync(join(dir, "archive/evals/2026-11-18/run-b"), { recursive: true });
    mkdirSync(join(dir, "archive/evals/2026-11-17/run-a"), { recursive: true });
    expect(findRunDir(dir, "run-b")).toBe(join(dir, "archive/evals/2026-11-18/run-b"));
    expect(() => findRunDir(dir, "run-z")).toThrowError(/no run run-z/);
    expect(() => findRunDir(dir, "../run-b")).toThrowError(/run id/);
    expect(() => findRunDir(dir, "")).toThrowError(/run id/);
  });
});
