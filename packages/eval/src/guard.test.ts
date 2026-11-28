// The subscription guard and the session ledger (plan 7H Task 8; Decision 17), without a server:
// fake provider reports, fake records and results, a ledger in a temp folder. The runs against a
// real server and the fake harness are `guard-run.test.ts`.
import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { main } from "./cli.ts";
import type { RunRecord } from "./generated/eval-types.ts";
import {
  type Caps,
  capsOf,
  checkSignIn,
  checkVariant,
  clampBudget,
  costStop,
  type GuardedHarness,
  isApiKeyVar,
  preflight,
  type ProviderInfo,
  scrubEnv,
  SESSION_LIMITS,
  SubscriptionGuard,
} from "./guard.ts";
import { acquireLock, countSession, readLedger, runCount } from "./ledger.ts";
import type { ResultEntry } from "./results.ts";

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
const tmp = (): string => {
  const d = mkdtempSync(join(tmpdir(), "eval-guard-"));
  dirs.push(d);
  return d;
};

const CAPS: Caps = { maxSessions: 20, maxDaySessions: 40, allowMoreSessions: false };
const HARNESS_OF: Record<string, string> = { claude: "claudeCode", codex: "codex" };
/** A session's context; a CLI's comes with the plan sign-in the driver read right before it. */
const ctx = (cli: string, task: string, attempt = 1) => {
  const harness = HARNESS_OF[cli] ?? "fake";
  return { key: `${cli}:${task}:${attempt}`, cli, variant: `${cli}:m`, harness, task, attempt, signIn: { harness, ok: true } };
};

function guardIn(dir: string, o: Partial<ConstructorParameters<typeof SubscriptionGuard>[0]> = {}): SubscriptionGuard {
  const runDir = join(dir, "run");
  mkdirSync(runDir, { recursive: true });
  return new SubscriptionGuard({ ledgerDir: dir, runId: "r1", runDir, caps: CAPS, ...o }).open();
}

function record(o: { harness?: string; provider?: string; costBasis?: string; money?: number; tokens?: number; id?: string } = {}): RunRecord {
  return {
    v: 1,
    session: {
      id: o.id ?? "s1",
      harness: o.harness ?? "claudeCode",
      provider: o.provider ?? "anthropic",
      status: "idle",
      createdAt: 1,
      usage: { input: o.tokens ?? 100, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, moneyMicros: o.money ?? 0, ...(o.costBasis === undefined ? {} : { costBasis: o.costBasis }) },
    },
    runs: [],
    nodes: [],
    txs: [],
    outcomes: [],
    approvals: [],
  };
}

function result(cli: string, task: string, status: "ok" | "infra", o: { planLimit?: boolean; stopReason?: string; rec?: RunRecord } = {}): ResultEntry {
  const process = { success: status === "ok", modelCalls: 1, toolCalls: 0, finErrors: {}, retries: 0, undos: 0, tokens: 100, wallMs: 1, approvalsAsked: 0, budgetStop: false, ...(o.planLimit ? { planLimit: true } : {}), ...(o.stopReason === undefined ? {} : { stopReason: o.stopReason }) };
  return { key: `${cli}:${task}:1`, cli, variant: `${cli}:m`, task, attempt: 1, score: { task, checks: [], success: status === "ok", process, status }, record: o.rec ?? record({ costBasis: "subscription" }) };
}

const after = (g: SubscriptionGuard, r: ResultEntry) => g.afterSession({ ...ctx(r.cli, r.task), result: r });

const claude: GuardedHarness = { cli: "claude", variant: "claudeCode:default", harness: "claudeCode", startFields: () => ({ harness: "claudeCode" }) };

describe("variants and sign-ins", () => {
  it("openrouter_refused: OpenRouter, and the built-in agent off the local preset, are paid", async () => {
    const h: GuardedHarness = { cli: "x", variant: "builtin:m", harness: "builtin", startFields: () => ({ harness: "builtin" }) };
    expect(() => checkVariant(h, { harness: "builtin", provider: "openrouter" })).toThrow(expect.objectContaining({ code: "EVAL_PAID_PROVIDER" }));
    expect(() => checkVariant(h, { harness: "claudeCode", provider: "openrouter" })).toThrow(expect.objectContaining({ code: "EVAL_PAID_PROVIDER" }));
    expect(() => checkVariant(h, { harness: "builtin" })).toThrow(expect.objectContaining({ code: "EVAL_PAID_PROVIDER" }));
    expect(() => checkVariant(h, { harness: "plugin" })).toThrow(expect.objectContaining({ code: "EVAL_PAID_PROVIDER" }));
    for (const ok of [{ harness: "builtin", provider: "local" }, { harness: "fake" }, { harness: "claudeCode" }, { harness: "codex" }]) expect(() => checkVariant(h, ok)).not.toThrow();
    // As a run names it: refused before anything starts.
    const errs: string[] = [];
    const code = await main(["plan", "--cli", "openrouter:some/model", "--root", tmp()], { log: () => {}, error: (s) => errs.push(s) });
    expect(code).toBe(1);
    expect(errs.join("\n")).toContain("EVAL_PAID_PROVIDER");
  });

  const report = (p: Partial<ProviderInfo> & { harness: string }): ProviderInfo[] => [{ detected: true, signedIn: true, ...p }];

  it("api_key_sign_in_refused: Claude Code on console, apiKey or Bedrock, Codex on an API key", () => {
    for (const authMethod of ["console", "apiKey", "amazonBedrock"]) {
      const c = checkSignIn("claudeCode", report({ harness: "claudeCode", authMethod }));
      expect(c, authMethod).toMatchObject({ ok: false, authMethod });
      expect(c.reason).toContain("not a plan");
    }
    expect(checkSignIn("codex", report({ harness: "codex", authMethod: "apiKey" }))).toMatchObject({ ok: false });
    // The plan sign-ins, with what preflight may show, never the account label.
    expect(checkSignIn("claudeCode", report({ harness: "claudeCode", authMethod: "claude.ai", accountHash: "0a1b2c3d" }))).toEqual({ harness: "claudeCode", ok: true, authMethod: "claude.ai", accountHash: "0a1b2c3d" });
    const codex = [{ harness: "codex", detected: true, signedIn: true, authMethod: "chatgpt", planType: "pro", accountHash: "deadbeef", account: "someone@example.org" }];
    expect(checkSignIn("codex", codex)).toEqual({ harness: "codex", ok: true, authMethod: "chatgpt", planType: "pro", accountHash: "deadbeef" });
    const p = preflight({ harnesses: [claude], tasks: ["t"], skipped: [], signIns: [checkSignIn("claudeCode", report({ harness: "claudeCode", authMethod: "apiKey" }))], removed: [], caps: CAPS, ledgerDir: tmp() });
    expect(p.refused).toEqual([expect.stringContaining("EVAL_NOT_SUBSCRIPTION")]);
    expect(p.lines.join("\n")).toContain("sign-in claude: authMethod apiKey: refused");
    const ok = preflight({ harnesses: [{ ...claude, cli: "codex", harness: "codex" }], tasks: ["t"], skipped: [], signIns: [checkSignIn("codex", codex)], removed: [], caps: CAPS, ledgerDir: tmp() });
    expect(ok.refused).toEqual([]);
    expect(ok.lines.join("\n")).toContain("authMethod chatgpt, planType pro, accountHash deadbeef: plan sign-in");
    expect(ok.lines.join("\n")).not.toContain("someone");
  });

  it("unclassified_sign_in_refused: no value, an unknown one, signed out, not installed, not reported", () => {
    const cases: Array<[string, ProviderInfo[]]> = [
      ["no authMethod", report({ harness: "claudeCode" })],
      ["unknown authMethod", report({ harness: "claudeCode", authMethod: "sso" })],
      ["an odd value", report({ harness: "claudeCode", authMethod: "claude.ai; rm -rf" })],
      ["signed out", report({ harness: "claudeCode", authMethod: "claude.ai", signedIn: false })],
      ["sign-in unknown", report({ harness: "claudeCode", authMethod: "claude.ai", signedIn: null })],
      ["not installed", report({ harness: "claudeCode", authMethod: "claude.ai", detected: false })],
      ["not reported", report({ harness: "codex", authMethod: "chatgpt" })],
    ];
    for (const [what, providers] of cases) expect(checkSignIn("claudeCode", providers), what).toMatchObject({ ok: false });
    expect(checkSignIn("claudeCode", report({ harness: "claudeCode", authMethod: "claude.ai; rm -rf" })).authMethod).toBe("other");
    // A harness with no plan sign-in the guard knows.
    expect(checkSignIn("plugin", report({ harness: "plugin", authMethod: "claude.ai" }))).toMatchObject({ ok: false });
  });

  it("non_subscription_cost_basis_stops_run: after a session, only a plan's or a free session goes on", () => {
    for (const r of [record({ costBasis: "reported" }), record({ costBasis: "priced" }), record({ costBasis: "unknown" }), record({}), record({ harness: "codex", costBasis: "reported", money: 5 }), record({ harness: "fake", money: 3, costBasis: "reported" })]) {
      expect(costStop(r), JSON.stringify(r.session)).toMatch(/cost basis/);
    }
    for (const r of [record({ costBasis: "subscription" }), record({ harness: "fake", provider: "fake", costBasis: "unknown" }), record({ harness: "builtin", provider: "local", costBasis: "priced" }), record({ tokens: 0 }), null]) {
      expect(costStop(r), JSON.stringify(r?.session)).toBeUndefined();
    }
    const dir = tmp();
    const g = guardIn(dir);
    expect(after(g, result("claude", "a", "ok"))).toEqual({ go: true });
    const v = after(g, result("claude", "b", "ok", { rec: record({ costBasis: "reported", money: 1200 }) }));
    expect(v).toMatchObject({ stop: "run" });
    expect(JSON.parse(readFileSync(join(dir, "run", "guard.json"), "utf8")).runStopped).toMatch(/cost basis reported/);
    g.close();
  });
});

describe("the environment and the limits", () => {
  it("names the API-key variables and removes them, never echoing a value", () => {
    for (const n of ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "OPENAI_API_KEY", "CODEX_API_KEY", "OPENROUTER_API_KEY", "FIN_TEST_KEY", "FIN_OPENROUTER_KEY"]) expect(isApiKeyVar(n), n).toBe(true);
    // Widened (batch B review): any `*_API_KEY`, the endpoints, the Bedrock and Vertex switches and
    // token, and what finisherd never passes to an agent (`apps/finisherd/src/env.ts` `secretName`).
    const widened = [
      "GEMINI_API_KEY",
      "AZURE_OPENAI_API_KEY",
      "some_api_key",
      "ANTHROPIC_BASE_URL",
      "OPENAI_BASE_URL",
      "OPENAI_ORG_ID",
      "CLAUDE_CODE_USE_BEDROCK",
      "CLAUDE_CODE_USE_VERTEX",
      "CLAUDE_CODE_OAUTH_TOKEN",
      "CLAUDECODE",
      "AWS_BEARER_TOKEN_BEDROCK",
      "CODEX_ACCESS_TOKEN",
    ];
    for (const n of widened) expect(isApiKeyVar(n), n).toBe(true);
    for (const n of ["FIN_SECRETS_KEY_FILE", "FIN_KEYBOARD", "PATH", "ANTHROPIC_MODEL", "KEY", "AWS_REGION", "HOME"]) expect(isApiKeyVar(n), n).toBe(false);
    const env: Record<string, string | undefined> = { PATH: "/bin", OPENAI_API_KEY: "planted", FIN_X_KEY: "planted", ANTHROPIC_BASE_URL: "planted", CLAUDE_CODE_USE_BEDROCK: "1", AWS_BEARER_TOKEN_BEDROCK: "planted", AZURE_OPENAI_API_KEY: "planted" };
    expect(scrubEnv(env)).toEqual(["ANTHROPIC_BASE_URL", "AWS_BEARER_TOKEN_BEDROCK", "AZURE_OPENAI_API_KEY", "CLAUDE_CODE_USE_BEDROCK", "FIN_X_KEY", "OPENAI_API_KEY"]);
    expect(env).toEqual({ PATH: "/bin" });
    // The preflight lists every removed name.
    const p = preflight({ harnesses: [claude], tasks: [], skipped: [], signIns: [], removed: ["ANTHROPIC_BASE_URL", "CLAUDE_CODE_USE_BEDROCK"], caps: CAPS, ledgerDir: tmp() });
    expect(p.lines.join("\n")).toContain("removed from the environment: ANTHROPIC_BASE_URL, CLAUDE_CODE_USE_BEDROCK");
  });

  it("clamps every task's budget to the per-session limits", () => {
    expect(clampBudget({})).toEqual(SESSION_LIMITS);
    expect(clampBudget({ tokens: 2_000_000, wallMs: 3_600_000, modelCallsPerRun: 200, toolCallsPerRun: 50, moneyMicros: null })).toEqual({ ...SESSION_LIMITS, toolCallsPerRun: 50, moneyMicros: null });
    expect(clampBudget({ tokens: 1000, wallMs: 60_000, modelCallsPerRun: 5 })).toEqual({ tokens: 1000, wallMs: 60_000, modelCallsPerRun: 5 });
    expect(SESSION_LIMITS).toEqual({ tokens: 600_000, wallMs: 1_200_000, modelCallsPerRun: 60 });
  });
});

describe("the sign-in right before each start", () => {
  it("paid_sign_in_at_start_refused: a CLI no longer on a plan sign-in when its session would start is stopped, not counted", () => {
    const dir = tmp();
    const g = guardIn(dir);
    expect(g.beforeSession(ctx("claude", "a"))).toEqual({ go: true });
    const paid = checkSignIn("claudeCode", [{ harness: "claudeCode", detected: true, signedIn: true, authMethod: "console" }]);
    expect(g.beforeSession({ ...ctx("claude", "b"), signIn: paid })).toEqual({ stop: "cli", reason: expect.stringMatching(/^notSubscription \(claudeCode is signed in with console/) });
    expect(g.beforeSession(ctx("claude", "c"))).toMatchObject({ stop: "cli", reason: expect.stringContaining("notSubscription") }); // stays stopped
    expect(g.beforeSession(ctx("codex", "a"))).toEqual({ go: true }); // another CLI goes on
    expect(readLedger(dir).sessions.map((e) => e.key)).toEqual(["claude:a:1", "codex:a:1"]);
    expect(JSON.parse(readFileSync(join(dir, "run", "guard.json"), "utf8")).stopped).toEqual({ claude: expect.stringContaining("notSubscription") });
    g.close();
  });

  it("unchecked_sign_in_fails_closed: a CLI's start with no sign-in read (or an unclassified one) is refused; a free harness needs none", () => {
    const dir = tmp();
    const g = guardIn(dir);
    const { signIn: _, ...bare } = ctx("claude", "a");
    expect(g.beforeSession(bare)).toMatchObject({ stop: "cli", reason: expect.stringContaining("notSubscription") });
    const odd = checkSignIn("codex", [{ harness: "codex", detected: true, signedIn: true, authMethod: "somethingNew" }]);
    expect(g.beforeSession({ ...ctx("codex", "a"), signIn: odd })).toMatchObject({ stop: "cli" });
    const { signIn: __, ...fake } = ctx("fake", "a");
    expect(g.beforeSession(fake)).toEqual({ go: true });
    expect(readLedger(dir).sessions.map((e) => e.key)).toEqual(["fake:a:1"]);
    g.close();
  });
});

describe("the ledger and the caps", () => {
  it("twenty_sessions_cap: the 21st session of a CLI in a run is not started", () => {
    const dir = tmp();
    const g = guardIn(dir);
    for (let i = 1; i <= 20; i++) expect(g.beforeSession(ctx("claude", `t${i}`)), `session ${i}`).toEqual({ go: true });
    expect(g.beforeSession(ctx("claude", "t21"))).toMatchObject({ stop: "cli", reason: expect.stringContaining("sessionCap") });
    // Another CLI has its own 20.
    expect(g.beforeSession(ctx("codex", "t1"))).toEqual({ go: true });
    expect(readLedger(dir).sessions).toHaveLength(21);
    expect(capsOf({})).toEqual(CAPS);
    g.close();
  });

  it("more_needs_flag: over 20 per run needs --allow-more-sessions, which is recorded", async () => {
    expect(() => capsOf({ maxSessions: 21 })).toThrow(expect.objectContaining({ code: "EVAL_SESSION_CAP" }));
    expect(() => capsOf({ maxSessions: 0 })).toThrow(expect.objectContaining({ code: "EVAL_SESSION_CAP" }));
    expect(capsOf({ maxSessions: 10 })).toMatchObject({ maxSessions: 10, allowMoreSessions: false });
    const caps = capsOf({ maxSessions: 25, allowMoreSessions: true });
    const dir = tmp();
    const g = guardIn(dir, { caps });
    expect(JSON.parse(readFileSync(join(dir, "run", "guard.json"), "utf8")).caps).toEqual({ maxSessions: 25, maxDaySessions: 40, allowMoreSessions: true });
    for (let i = 1; i <= 25; i++) expect(g.beforeSession(ctx("claude", `t${i}`))).toEqual({ go: true });
    expect(g.beforeSession(ctx("claude", "t26"))).toMatchObject({ stop: "cli" });
    g.close();
    const errs: string[] = [];
    expect(await main(["plan", "--cli", "fake", "--max-sessions", "21", "--root", tmp()], { log: () => {}, error: (s) => errs.push(s) })).toBe(2);
    expect(errs.join("\n")).toContain("--allow-more-sessions");
  });

  it("more_day_sessions_needs_flag: over 40 a day needs --allow-more-sessions, which is recorded", async () => {
    expect(() => capsOf({ maxDaySessions: 41 })).toThrow(expect.objectContaining({ code: "EVAL_SESSION_CAP", message: expect.stringContaining("--allow-more-sessions") }));
    expect(() => capsOf({ maxDaySessions: 0 })).toThrow(expect.objectContaining({ code: "EVAL_SESSION_CAP" }));
    expect(capsOf({ maxDaySessions: 40 })).toMatchObject({ maxDaySessions: 40, allowMoreSessions: false });
    expect(capsOf({ maxDaySessions: 10 })).toMatchObject({ maxDaySessions: 10 });
    const caps = capsOf({ maxDaySessions: 60, allowMoreSessions: true });
    const dir = tmp();
    const g = guardIn(dir, { caps });
    expect(JSON.parse(readFileSync(join(dir, "run", "guard.json"), "utf8")).caps).toEqual({ maxSessions: 20, maxDaySessions: 60, allowMoreSessions: true });
    g.close();
    const errs: string[] = [];
    expect(await main(["plan", "--cli", "fake", "--max-day-sessions", "41", "--root", tmp()], { log: () => {}, error: (s) => errs.push(s) })).toBe(2);
    expect(errs.join("\n")).toContain("--allow-more-sessions");
  });

  it("day_cap_counts_previous_runs: today's sessions of every run count against --max-day-sessions", () => {
    const dir = tmp();
    const now = new Date("2026-11-19T10:00:00Z");
    for (let i = 0; i < 39; i++) countSession(dir, { cli: "claude", runId: `earlier${i % 3}`, key: `claude:t${i}:1` }, now);
    countSession(dir, { cli: "claude", runId: "yesterday", key: "claude:y:1" }, new Date("2026-11-18T10:00:00Z"));
    const g = guardIn(dir, { now: () => now });
    expect(g.beforeSession(ctx("claude", "a"))).toEqual({ go: true }); // the 40th today
    expect(g.beforeSession(ctx("claude", "b"))).toMatchObject({ stop: "cli", reason: expect.stringContaining("dayCap (40 on 2026-11-19") });
    expect(g.beforeSession(ctx("codex", "a"))).toEqual({ go: true });
    const p = preflight({ harnesses: [claude], tasks: ["a", "b"], skipped: [], signIns: [], removed: [], caps: CAPS, ledgerDir: dir, now });
    expect(p.lines.join("\n")).toContain("this run may use 0 (cap 20 per run; 40 of 40 used on 2026-11-19, Europe/Berlin)");
    g.close();
  });

  it("day_rollover_europe_berlin: the day turns at Berlin's midnight, winter and summer", () => {
    const dir = tmp();
    // 23:59:59 CET is still the 19th; 00:00 CET (23:00 UTC) is the 20th.
    countSession(dir, { cli: "claude", runId: "r0", key: "claude:a:1" }, new Date("2026-11-19T22:59:59Z"));
    countSession(dir, { cli: "claude", runId: "r0", key: "claude:b:1" }, new Date("2026-11-19T23:00:00Z"));
    // Summer time: 23:59 CEST is 21:59 UTC; 00:00 CEST is 22:00 UTC.
    countSession(dir, { cli: "claude", runId: "r0", key: "claude:c:1" }, new Date("2026-07-01T21:59:00Z"));
    countSession(dir, { cli: "claude", runId: "r0", key: "claude:d:1" }, new Date("2026-07-01T22:00:00Z"));
    expect(readLedger(dir).sessions.map((e) => e.day)).toEqual(["2026-11-19", "2026-11-20", "2026-07-01", "2026-07-02"]);
    const g = guardIn(dir, { caps: { ...CAPS, maxDaySessions: 1 }, now: () => new Date("2026-11-20T22:59:00Z") });
    expect(g.beforeSession(ctx("claude", "x"))).toMatchObject({ stop: "cli" }); // the 20th has one
    g.close();
    const h = guardIn(dir, { runId: "r2", caps: { ...CAPS, maxDaySessions: 1 }, now: () => new Date("2026-11-20T23:00:00Z") });
    expect(h.beforeSession(ctx("claude", "x"))).toEqual({ go: true }); // the 21st has none
    h.close();
  });

  it("resumed_key_across_midnight: a key resumed on a new Berlin day is counted on that day too, once", () => {
    const dir = tmp();
    const day1 = new Date("2026-11-19T22:59:59Z"); // 23:59:59 CET on the 19th
    const day2 = new Date("2026-11-19T23:00:01Z"); // 00:00:01 CET on the 20th
    const g = guardIn(dir, { now: () => day1 });
    expect(g.beforeSession(ctx("claude", "a"))).toEqual({ go: true });
    g.close();
    // The runner crashed before the start; the resume after midnight starts the session today.
    const r = guardIn(dir, { now: () => day2 });
    expect(r.beforeSession(ctx("claude", "a"))).toEqual({ go: true });
    expect(r.beforeSession(ctx("claude", "a"))).toEqual({ go: true });
    r.close();
    const l = readLedger(dir);
    expect(l.sessions.map((e) => [e.key, e.day])).toEqual([
      ["claude:a:1", "2026-11-19"],
      ["claude:a:1", "2026-11-20"],
    ]);
    // The run's own cap counts the key once.
    expect(runCount(l, "claude", "r1")).toBe(1);
  });

  it("counts a key once per run, however often it is resumed, and refuses a ledger it cannot read", () => {
    const dir = tmp();
    const g = guardIn(dir);
    expect(g.beforeSession(ctx("claude", "a"))).toEqual({ go: true });
    expect(g.beforeSession(ctx("claude", "a"))).toEqual({ go: true });
    expect(g.beforeSession(ctx("claude", "a", 2))).toEqual({ go: true }); // the infra retry is a session too
    expect(readLedger(dir).sessions.map((e) => e.key)).toEqual(["claude:a:1", "claude:a:2"]);
    g.close();
    writeFileSync(join(dir, "ledger.json"), "{not json");
    expect(() => readLedger(dir)).toThrow(expect.objectContaining({ code: "EVAL_LEDGER_FILE" }));
  });

  it("second_run_refused_while_locked: one run holds the ledger at a time", () => {
    const dir = tmp();
    const a = acquireLock(dir, "run-a");
    expect(JSON.parse(readFileSync(join(dir, "ledger.lock"), "utf8"))).toEqual({ runId: "run-a", pid: process.pid });
    expect(() => acquireLock(dir, "run-b")).toThrow(expect.objectContaining({ code: "EVAL_LEDGER_LOCKED", message: expect.stringContaining("run run-a") }));
    expect(() => guardIn(dir, { runId: "run-c" })).toThrow(expect.objectContaining({ code: "EVAL_LEDGER_LOCKED" }));
    a.release();
    expect(existsSync(join(dir, "ledger.lock"))).toBe(false);
    acquireLock(dir, "run-b").release();
    // A guard that is not open counts nothing.
    const runDir = join(dir, "run");
    mkdirSync(runDir, { recursive: true });
    expect(() => new SubscriptionGuard({ ledgerDir: dir, runId: "x", runDir, caps: CAPS }).beforeSession(ctx("claude", "a"))).toThrow(/not open/);
  });

  it("stale_lock_waits_for_dead_runs_server: a dead holder's lock is not taken while that run's server runs", async () => {
    const dir = tmp();
    const dead = Number(spawnSync(process.execPath, ["-e", "process.stdout.write(String(process.pid))"], { encoding: "utf8" }).stdout);
    // A stand-in server: a live process whose pid `server.json` and `finisherd.json` both name.
    const server = spawn(process.execPath, ["-e", "setTimeout(() => {}, 60000)"], { stdio: "ignore" });
    try {
      const dataDir = join(dir, "2026-11-18", "crashed", "server");
      mkdirSync(dataDir, { recursive: true });
      writeFileSync(join(dataDir, "server.json"), JSON.stringify({ pid: server.pid, serverData: "." }));
      writeFileSync(join(dataDir, "finisherd.json"), JSON.stringify({ pid: server.pid, socket: "x", wsPort: 1 }));
      writeFileSync(join(dir, "ledger.lock"), JSON.stringify({ runId: "crashed", pid: dead }));
      expect(() => acquireLock(dir, "next")).toThrow(expect.objectContaining({ code: "EVAL_LEDGER_LOCKED", message: expect.stringContaining(`eval server (pid ${server.pid}) still runs`) }));
      // A resume of the crashed run itself takes it over: it waits for its own session.
      const own = acquireLock(dir, "crashed");
      expect(own.tookOver).toMatchObject({ runId: "crashed", pid: dead });
      own.release();
      writeFileSync(join(dir, "ledger.lock"), JSON.stringify({ runId: "crashed", pid: dead }));
      server.kill("SIGKILL");
      await new Promise((r) => server.once("exit", r));
      const next = acquireLock(dir, "next");
      expect(next.tookOver).toMatchObject({ runId: "crashed" });
      next.release();
    } finally {
      server.kill("SIGKILL");
    }
  });

  it("stale_lock_taken_over: a dead holder's lock, or one left empty, is taken after the check", () => {
    const dir = tmp();
    const dead = spawnSync(process.execPath, ["-e", "process.stdout.write(String(process.pid))"], { encoding: "utf8" });
    const deadPid = Number(dead.stdout);
    writeFileSync(join(dir, "ledger.lock"), JSON.stringify({ runId: "crashed", pid: deadPid }));
    const lines: string[] = [];
    const g = guardIn(dir, { log: (l) => lines.push(l) });
    expect(lines.join("\n")).toContain(`took over the ledger lock of run crashed (pid ${deadPid}, not running)`);
    expect(JSON.parse(readFileSync(join(dir, "ledger.lock"), "utf8"))).toEqual({ runId: "r1", pid: process.pid });
    g.close();
    // Empty (killed between create and write): refused while fresh, taken once it is old.
    writeFileSync(join(dir, "ledger.lock"), "");
    expect(() => acquireLock(dir, "r2")).toThrow(expect.objectContaining({ code: "EVAL_LEDGER_LOCKED" }));
    const old = new Date(Date.now() - 60_000);
    utimesSync(join(dir, "ledger.lock"), old, old);
    const l = acquireLock(dir, "r2");
    expect(l.tookOver).toBe("unreadable");
    l.release();
  });
});

describe("stop rules", () => {
  it("first_session_infra_stops_cli: a CLI whose first session ends infra stops (it is the smoke test)", () => {
    const g = guardIn(tmp());
    expect(after(g, result("claude", "a", "infra"))).toEqual({ stop: "cli", reason: "firstSessionInfra" });
    expect(g.beforeSession(ctx("claude", "a", 2))).toMatchObject({ stop: "cli" });
    // Another CLI is not stopped by it.
    expect(after(g, result("codex", "a", "ok"))).toEqual({ go: true });
    g.close();
  });

  it("two_infra_stop_cli: two infra results in a row stop the CLI; one between oks does not", () => {
    const g = guardIn(tmp());
    expect(after(g, result("claude", "a", "ok"))).toEqual({ go: true });
    expect(after(g, result("claude", "b", "infra"))).toEqual({ go: true });
    expect(after(g, result("claude", "c", "ok"))).toEqual({ go: true });
    expect(after(g, result("claude", "d", "infra"))).toEqual({ go: true });
    expect(after(g, result("claude", "e", "infra"))).toEqual({ stop: "cli", reason: "twoInfra" });
    g.close();
    // A resume starts from the run's results: stopped again, nothing more starts.
    const dir = tmp();
    const r = guardIn(dir, { history: [result("claude", "a", "ok"), result("claude", "b", "infra"), result("claude", "c", "infra")] });
    expect(r.beforeSession(ctx("claude", "d"))).toMatchObject({ stop: "cli", reason: "twoInfra" });
    expect(readLedger(dir).sessions).toEqual([]);
    r.close();
  });

  it("resume_reapplies_cost_stop: a costly result before a crash stops the resumed run before anything starts", () => {
    const dir = tmp();
    const costly = result("claude", "a", "ok", { rec: record({ costBasis: "api", money: 1200 }) });
    const lines: string[] = [];
    const g = guardIn(dir, { history: [costly], log: (l) => lines.push(l) });
    expect(g.runStopped).toMatch(/cost basis api/);
    expect(JSON.parse(readFileSync(join(dir, "run", "guard.json"), "utf8")).runStopped).toMatch(/cost basis api/);
    expect(g.beforeSession(ctx("claude", "b"))).toMatchObject({ stop: "run" });
    expect(g.beforeSession(ctx("codex", "b"))).toMatchObject({ stop: "run" });
    expect(readLedger(dir).sessions).toEqual([]);
    expect(lines.join("\n")).toContain("the run stays stopped");
    g.close();
    // A plan's or a free result does not.
    const h = guardIn(tmp(), { history: [result("claude", "a", "ok")] });
    expect(h.runStopped).toBeUndefined();
    h.close();
  });

  it("plan_limit_stops_cli: a plan limit stops that CLI as planLimit, recorded", () => {
    const dir = tmp();
    const g = guardIn(dir);
    expect(after(g, result("claude", "a", "ok"))).toEqual({ go: true });
    expect(after(g, result("claude", "b", "infra", { planLimit: true }))).toEqual({ stop: "cli", reason: "planLimit" });
    expect(JSON.parse(readFileSync(join(dir, "run", "guard.json"), "utf8")).stopped).toEqual({ claude: "planLimit" });
    expect(g.beforeSession(ctx("claude", "c"))).toEqual({ stop: "cli", reason: "planLimit" });
    expect(g.beforeSession(ctx("codex", "c"))).toEqual({ go: true });
    g.close();
  });

  it("account_change_is_infra: a start refused for an account change stops that CLI as accountChanged, with no retry (Task 10)", () => {
    const dir = tmp();
    const g = guardIn(dir);
    expect(after(g, result("codex", "a", "ok"))).toEqual({ go: true });
    // Not the first session and not two infra in a row: the infra rules alone would retry it.
    expect(after(g, result("codex", "b", "infra", { stopReason: "PROVIDER_ACCOUNT_CHANGED" }))).toEqual({ stop: "cli", reason: "accountChanged" });
    expect(JSON.parse(readFileSync(join(dir, "run", "guard.json"), "utf8")).stopped).toEqual({ codex: "accountChanged" });
    expect(g.beforeSession(ctx("codex", "c"))).toEqual({ stop: "cli", reason: "accountChanged" });
    g.close();
    // A plan limit is the more specific stop.
    const h = guardIn(tmp());
    expect(after(h, result("codex", "a", "ok"))).toEqual({ go: true });
    expect(after(h, result("codex", "b", "infra", { planLimit: true, stopReason: "PROVIDER_ACCOUNT_CHANGED" }))).toEqual({ stop: "cli", reason: "planLimit" });
    h.close();
  });
});
