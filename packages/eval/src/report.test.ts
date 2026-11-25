// The per-task report (plan 7H Decision 11): goldens over synthetic results, the ambiguous rules,
// and "metrics, codes and hashes only". `UPDATE_GOLDEN=1` rewrites the goldens (review the diff).
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { recordOf, READ_COLUMNS } from "./record.ts";
import { ambiguousOf, renderReport, repeatCommand, repeatCommands } from "./report.ts";
import { CATCHES, recordFor, resultOf, runA, runB, skippedOf } from "./report.fixtures.ts";
import { appendResult, readResults } from "./results.ts";

const GOLDEN = join(dirname(fileURLToPath(import.meta.url)), "__golden__");
const SECRET = "planted-secret-7h-5e2a81";

function golden(name: string, actual: string): void {
  const path = join(GOLDEN, name);
  if (process.env.UPDATE_GOLDEN === "1") {
    mkdirSync(GOLDEN, { recursive: true });
    writeFileSync(path, actual);
  }
  expect(existsSync(path), `${name} is missing: run with UPDATE_GOLDEN=1`).toBe(true);
  expect(actual).toBe(readFileSync(path, "utf8"));
}

describe("summary.md", () => {
  it("summary_golden", () => {
    golden("summary.md", renderReport({ runId: "run-b", results: runB(), catches: CATCHES }));
  });

  it("against_golden: fixed and broke are marked", () => {
    const md = renderReport({ runId: "run-b", results: runB(), catches: CATCHES, against: { runId: "run-a", results: runA() } });
    golden("against.md", md);
    expect(md).toMatch(/title-card[^\n]*codex[^\n]*FAIL → fixed/);
    expect(md).toMatch(/crossfade-all[^\n]*claude[^\n]*pass → broke/);
    // The same result as before carries no mark.
    expect(md).not.toMatch(/undo-wrong-edit[^\n]*(fixed|broke)/);
  });

  it("a row per task and CLI in run order (variants alternate), the latest attempt standing", () => {
    const md = renderReport({ runId: "run-b", results: runB(), catches: CATCHES });
    const rows = md.split("\n").filter((l) => /^\| (title-card|crossfade-all|mute-range|undo-wrong-edit) /.test(l));
    expect(rows.map((r) => r.split("|").slice(1, 3).map((c) => c.trim()).join(" "))).toEqual([
      "title-card claude",
      "title-card codex",
      "crossfade-all claude",
      "crossfade-all codex",
      "mute-range claude",
      "mute-range codex",
      "undo-wrong-edit claude",
      "undo-wrong-edit codex",
    ]);
    // undo-wrong-edit on claude: infra, then a pass on the retry: the pass stands.
    expect(rows[6]).toContain("pass (try 2)");
    expect(rows[4]).toContain("infra");
  });

  it("lists failed checks with reasons and the task's catches line", () => {
    const md = renderReport({ runId: "run-b", results: runB(), catches: CATCHES });
    expect(md).toContain("Applying one op to every match, not just the first.");
    expect(md).toContain("cuts");
    expect(md).toContain("3 of 4 cuts have a 12-frame transition");
    expect(md).toContain("(optional)");
    // A task that passed prints no catches line under failures.
    const failures = md.slice(md.indexOf("## Failures"), md.indexOf("## Ambiguous"));
    expect(failures).not.toContain(CATCHES["title-card"]);
    expect(md).toContain("ITEM_NOT_FOUND×2");
    expect(md).toContain("TRACK_LOCKED×1");
  });

  it("lists skipped tasks with their reasons and gives a totals line per CLI", () => {
    const md = renderReport({ runId: "run-b", results: runB(), catches: CATCHES });
    expect(md).toMatch(/## Skipped\n\n- libri-keep-passage: needs 8C\n/);
    expect(md).toMatch(/\*\*claude\*\*[^\n]*2 passed[^\n]*1 failed[^\n]*1 infra/);
    expect(md).toMatch(/\*\*codex\*\*[^\n]*3 passed[^\n]*1 failed/);
  });
});

describe("ambiguous results", () => {
  const find = (rs: ReturnType<typeof ambiguousOf>, task: string, cli: string) => rs.find((a) => a.task === task && a.cli === cli);

  it("ambiguous_rules", () => {
    const amb = ambiguousOf(runB(), runA());
    // Infra after its retry.
    expect(find(amb, "mute-range", "claude")?.reasons.join(";")).toMatch(/infra .*after 2 tries/);
    // A budget stop, though the checks passed.
    expect(find(amb, "mute-range", "codex")?.reasons.join(";")).toMatch(/modelCallCap/);
    // A changed result against the earlier run, either way.
    expect(find(amb, "crossfade-all", "claude")?.reasons.join(";")).toMatch(/pass → FAIL/);
    expect(find(amb, "title-card", "codex")?.reasons.join(";")).toMatch(/FAIL → pass/);
    // Not ambiguous: same as before; an infra that a retry cleared; a skipped task.
    expect(find(amb, "crossfade-all", "codex")).toBeUndefined();
    expect(find(amb, "undo-wrong-edit", "claude")).toBeUndefined();
    expect(find(amb, "title-card", "claude")).toBeUndefined();
    expect(find(amb, "libri-keep-passage", "claude")).toBeUndefined();
    expect(amb).toHaveLength(4);
  });

  it("without --against only infra and budget stops are ambiguous", () => {
    const amb = ambiguousOf(runB());
    expect(amb.map((a) => `${a.task}/${a.cli}`)).toEqual(["mute-range/claude", "mute-range/codex"]);
  });

  it("budget_stop_is_the_servers_cap_codes_only", () => {
    // `modelCallCap` and `toolCallCap` (the loop's run caps) and `BUDGET_EXCEEDED` are budget stops.
    for (const stop of ["modelCallCap", "toolCallCap", "BUDGET_EXCEEDED"]) {
      const amb = ambiguousOf([resultOf({ cli: "codex", task: "w", stop })]);
      expect(amb.map((a) => a.reasons.join(";")), stop).toEqual([`stopped by ${stop}`]);
    }
    // Codes that only look like one: a tool's, a job's or a wait's timeout, and a clean end.
    for (const stop of ["TOOL_TIMEOUT", "JOB_TIMEOUT", "WAIT_TIMEOUT", "endTurn"]) {
      expect(ambiguousOf([resultOf({ cli: "codex", task: "w", stop })]), stop).toEqual([]);
    }
    // The report reads the flag fin-eval wrote, not the code's spelling.
    const flagged = resultOf({ cli: "codex", task: "w", stop: "someNewCap" });
    expect(ambiguousOf([{ ...flagged, score: { ...flagged.score, process: { ...flagged.score.process, budgetStop: true } } }])).toHaveLength(1);
    // Task 8: the wall-clock stop code does not exist on the server yet; add it to fin-eval's list then.
  });

  it("a result against an earlier infra or missing result is not a change", () => {
    const earlier = [resultOf({ cli: "claude", task: "t", status: "infra", stop: "PROVIDER_AUTH" })];
    expect(ambiguousOf([resultOf({ cli: "claude", task: "t" })], earlier)).toEqual([]);
    expect(ambiguousOf([resultOf({ cli: "claude", task: "t" })], [])).toEqual([]);
  });

  it("gives the exact repeat command, tasks once each, in run order", () => {
    expect(repeatCommand("run-b", ["mute-range", "crossfade-all", "title-card"])).toBe("pnpm eval run --repeat run-b --only mute-range crossfade-all title-card");
    expect(repeatCommand("run-b", ["mute-range"], "claude")).toBe("pnpm eval run --repeat run-b --cli claude --only mute-range");
    const plain = renderReport({ runId: "run-b", results: runB(), catches: CATCHES });
    expect(plain).toContain("`pnpm eval run --repeat run-b --only mute-range`");
  });

  it("repeat_commands_are_per_cli", () => {
    const clis = ["claude", "codex"];
    // Different tasks ambiguous on each CLI: one command per CLI, each with its own `--cli`.
    const amb = ambiguousOf(runB(), runA());
    expect(repeatCommands("run-b", amb, clis)).toEqual([
      "pnpm eval run --repeat run-b --cli codex --only title-card mute-range",
      "pnpm eval run --repeat run-b --cli claude --only crossfade-all mute-range",
    ]);
    const md = renderReport({ runId: "run-b", results: runB(), catches: CATCHES, against: { runId: "run-a", results: runA() } });
    for (const c of repeatCommands("run-b", amb, clis)) expect(md).toContain(`\`${c}\``);
    expect(md).not.toContain("--only title-card crossfade-all mute-range");
    // The same tasks on every CLI of the run: one command for all of them.
    expect(repeatCommands("run-b", ambiguousOf(runB()), clis)).toEqual(["pnpm eval run --repeat run-b --only mute-range"]);
    // Only one CLI ambiguous for the task: `--cli` keeps the other CLI's session unspent.
    const one = [resultOf({ cli: "claude", task: "t", stop: "toolCallCap" }), resultOf({ cli: "codex", task: "t" })];
    expect(repeatCommands("r", ambiguousOf(one), clis)).toEqual(["pnpm eval run --repeat r --cli claude --only t"]);
    // A run of one CLI needs no `--cli`.
    expect(repeatCommands("r", ambiguousOf(one.slice(0, 1)), ["claude"])).toEqual(["pnpm eval run --repeat r --only t"]);
    expect(repeatCommands("r", [], clis)).toEqual([]);
  });

  it("a variant renders literally: markdown in it is escaped (#621)", () => {
    const md = renderReport({ runId: "r", results: [{ ...resultOf({ cli: "claude", task: "t" }), variant: "claudeCode:sonnet[1m]*x*_y_" }], catches: CATCHES });
    expect(md).toContain("Variants: claude = claudeCode:sonnet\\[1m\\]\\*x\\*\\_y\\_\n");
  });

  it("a variant's entity or address text renders literally (#621 review)", () => {
    const md = renderReport({ runId: "r", results: [{ ...resultOf({ cli: "claude", task: "t" }), variant: "builtin:a&amp;b@c.io" }], catches: CATCHES });
    expect(md).toContain("Variants: claude = builtin:a&amp;amp;b&#64;c.io\n");
  });

  it("an all-clear report has no ambiguous command", () => {
    const md = renderReport({ runId: "r", results: [resultOf({ cli: "claude", task: "t" })], catches: CATCHES });
    expect(md).toContain("## Ambiguous\n\nNone.");
    expect(md).not.toContain("--repeat");
  });
});

describe("content", () => {
  let dir: string;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "eval-report-"));
  });
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  /** A `control.db` with the tables the record reads, and a secret in every kind of payload. */
  function plantedRecord() {
    const db = new DatabaseSync(join(dir, "control.db"));
    for (const [table, cols] of Object.entries(READ_COLUMNS)) db.exec(`CREATE TABLE ${table} (${cols.map((c) => `"${c}"`).join(", ")})`);
    const node = db.prepare("INSERT INTO nodes (sessionId, seq, kind, callId, payload, blobRef) VALUES ('s1', ?, ?, ?, ?, NULL)");
    node.run(1, "message", null, JSON.stringify({ role: "assistant", blocks: [{ type: "text", text: `thinking ${SECRET}` }] }));
    node.run(2, "toolCall", "c1", JSON.stringify({ tool: "fin", input: { argv: ["text", "set", "g1", "--text", SECRET] } }));
    node.run(3, "toolResult", "c1", JSON.stringify({ ok: false, output: { stdout: { error: { code: "CAPTION_OVERFLOW", message: SECRET } } } }));
    node.run(4, "error", null, JSON.stringify({ code: "PROVIDER_UNAVAILABLE", message: SECRET }));
    node.run(5, "usage", null, JSON.stringify({ input: 1 }));
    db.close();
    return recordOf(
      {
        sessionInfo: { id: "s1", harness: "fake", provider: "fake", status: "idle", createdAt: 1, endedAt: 9, usage: { input: 5, output: 1, cacheRead: 0, cacheWrite: 0, reasoning: 0, moneyMicros: 0, costBasis: "free" } },
        runs: [{ seq: 1, trigger: "prompt", status: "completed", startedAt: 1, endedAt: 9, stopReason: "endTurn" }],
      },
      dir,
    );
  }

  it("report_has_no_content", () => {
    const base = resultOf({ cli: "claude", task: "title-card", failed: { text: `graphic g1 reads "${SECRET}", want "Hello"` } });
    const entry = { ...base, record: plantedRecord() };
    const jsonl = join(dir, "runs.jsonl");
    appendResult(jsonl, entry);
    appendResult(jsonl, resultOf({ cli: "codex", task: "title-card" }));
    const md = renderReport({ runId: "r", results: readResults(jsonl), catches: CATCHES, against: { runId: "q", results: [entry] } });
    expect(readFileSync(jsonl, "utf8")).not.toContain(SECRET);
    expect(md).not.toContain(SECRET);
    // The failure is still reported, with the quoted text taken out of its reason.
    expect(md).toContain("graphic g1 reads");
    expect(md).toMatch(/reads "…\(\d+ chars\)", want "…\(\d+ chars\)"/);
  });

  it("report_has_no_content: a failing wordsKept names word ids, so a planted secret in the words never reaches a report", () => {
    // The reason fin-eval writes for `wordsKept` over a table whose words hold the secret: the quote
    // is quoted, the dropped words are listed by id.
    const reason = `2 of 3 word(s) of "${SECRET} later" are dropped: w4, w5`;
    const base = resultOf({ cli: "claude", task: "keep-passage", failed: { "keeps-quote": reason } });
    const jsonl = join(dir, "runs.jsonl");
    appendResult(jsonl, { ...base, record: plantedRecord() });
    const md = renderReport({ runId: "r", results: readResults(jsonl), catches: {} });
    expect(readFileSync(jsonl, "utf8")).not.toContain(SECRET);
    expect(md).not.toContain(SECRET);
    expect(md).toContain("w4, w5");
  });

  it("a reason is one line and bounded", () => {
    const long = `bad\n${"x".repeat(1000)}`;
    const md = renderReport({ runId: "r", results: [resultOf({ cli: "claude", task: "t", failed: { c: long } })], catches: {} });
    const line = md.split("\n").find((l) => l.includes("✗ c"))!;
    expect(line.length).toBeLessThan(400);
    expect(line).toContain("bad xxx");
  });

  it("a record is only what record.ts writes: no result passes a text field in", () => {
    expect(recordFor({ cli: "claude", task: "t" })).not.toHaveProperty("prompt");
    expect(skippedOf("claude", "t", "needs 8C").record).toBeNull();
  });
});
