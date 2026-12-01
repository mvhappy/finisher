// The hook engine (7F plan Task 4; Decisions 1, 3, 4, 5, 8, 18, 21): the layers in order and
// each file in its order, the first block stops a blocking chain, context replies concatenate
// (64 KiB in all), a failure follows `onTimeout` (`PreMerge` fails closed), an unreadable layer
// blocks, `match` and `principals` filter, `PostCommand` and observe-only events run off the
// caller's path on one bounded queue whose hooks are resolved when the event runs, a block is
// audited without its reason, the counters `server.status` reports, and the cost contract: an
// event with no hook costs one map lookup and one `stat` per applying configuration file.
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, join } from "node:path";
import { HOOK_CLASSES, type HookEvent, type HookLayer, type Principal, type Session } from "@finisher/contracts";
import { sandboxStatus } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, onTestFinished, test, vi } from "vitest";
import { openCpuWait, timedLessWaitSync } from "../scripts/cpu-wait.ts";
import type { AuditInput } from "../src/control/audit.ts";
import type { ProjectTrust } from "../src/agent/rule-store.ts";
import { type ConfiguredHook, HookConfig, listedHook } from "../src/hooks/config.ts";
import { stripRoots } from "../src/plugins/scrub.ts";
import { buildHooks } from "../src/hooks/wiring.ts";
import { type HookAt, hookBlockedError, type HookNotice, type HookOutcome, makeHookEngine, type HookEngineDeps, type HookEngineImpl } from "../src/hooks/engine.ts";
import type { HookRun } from "../src/hooks/process.ts";
import { commandNaming } from "../src/agent/command-of.ts";
import { AgentServer } from "./support/agent-server.ts";
import { ALIAS_REGISTRY, aliasTx } from "./support/alias-registry.ts";
import { ok } from "./support/ndjson-client.ts";

const FAKE = join(import.meta.dirname, "fixtures", "hooks", "fake-hook.mjs");
const DIRECT = () => ({ ...sandboxStatus(), hook: { kind: "disabled" as const, reason: "profileNotReady" as const } });

let tmp: string;
const engines: HookEngineImpl[] = [];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "hooks-engine-")));
});
afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
});

const principal = (kind: Principal["kind"], id: string = kind): Principal => ({ kind, id, scopes: [], projects: "*", branches: "*", human: kind !== "agent" });
const AGENT = principal("agent", "s1");
const LOCAL = principal("local");
const SESSION = { id: "s1", projectId: "p1", harness: "fake", role: "editor", mode: "draft", rootBranch: "b1" } as unknown as Session;
const at = (over: Partial<HookAt> = {}): HookAt => ({ projectId: "p1", principal: AGENT, session: SESSION, ...over });

interface Fixture {
  readonly serverData: string;
  readonly dir: string;
  readonly config: HookConfig;
  readonly trusts: Map<string, ProjectTrust>;
  readonly audits: AuditInput[];
  readonly notices: Array<{ at: HookAt; notice: HookNotice }>;
  readonly delivered: Array<{ event: HookEvent; outcome: HookOutcome }>;
  readonly logs: string[];
}

function fixture(): Fixture {
  const serverData = join(tmp, "server-data");
  const dir = join(tmp, "P");
  mkdirSync(join(serverData, "projects", "p1"), { recursive: true });
  mkdirSync(dir, { recursive: true });
  copyFileSync(FAKE, join(dir, "fake-hook.mjs"));
  copyFileSync(FAKE, join(serverData, "fake-hook.mjs"));
  copyFileSync(FAKE, join(serverData, "projects", "p1", "fake-hook.mjs"));
  const trusts = new Map<string, ProjectTrust>();
  const config = new HookConfig({ serverData, trustOf: (id) => trusts.get(id), dirOf: (id) => (id === "p1" ? dir : undefined) });
  return { serverData, dir, config, trusts, audits: [], notices: [], delivered: [], logs: [] };
}

function engine(f: Fixture, over: Partial<HookEngineDeps> = {}): HookEngineImpl {
  const e = makeHookEngine({
    config: f.config,
    serverData: f.serverData,
    audit: { append: (a) => void f.audits.push(a) },
    notices: { notice: (a, notice) => void f.notices.push({ at: a, notice }), deliver: (_a, event, outcome) => void f.delivered.push({ event, outcome }) },
    process: { status: DIRECT },
    log: (m) => void f.logs.push(m),
    ...over,
  });
  engines.push(e);
  return e;
}

/** The fake hook as configured in any layer: `run: ["node", "fake-hook.mjs", <args…>], file: "fake-hook.mjs"`. */
const hook = (id: string, event: HookEvent, args: readonly string[], more: Record<string, unknown> = {}) => ({ id, event, run: ["node", "fake-hook.mjs", ...args], file: "fake-hook.mjs", ...more });
const ctx = (text: string) => ["--reply", `context:${text}`];
const block = (reason: string) => ["--reply", `block:${reason}`];
/** Writes `marker` (an absolute path) when it runs: proof that it started. */
const mark = (marker: string) => ["--write", marker];

const managed = (f: Fixture, hooks: unknown[]) => writeFileSync(join(f.serverData, "managed-settings.json"), JSON.stringify({ hooks }));
const user = (f: Fixture, hooks: unknown[]) => writeFileSync(join(f.serverData, "settings.json"), JSON.stringify({ hooks }));
const local = (f: Fixture, hooks: unknown[]) => writeFileSync(join(f.serverData, "projects", "p1", "hooks.json"), JSON.stringify({ hooks }));
function project(f: Fixture, hooks: unknown[], trust = true): void {
  writeFileSync(join(f.dir, "finisher.hooks.json"), JSON.stringify({ hooks }));
  if (!trust) return;
  const hooksHash = f.config.list("p1").hooksHash;
  if (hooksHash === undefined) throw new Error("not trustable");
  f.trusts.set("p1", { projectId: "p1", rulesHash: "none", hooksHash, trustedAt: 0, by: "console:owner" });
}

const fire = (e: HookEngineImpl, event: HookEvent, a: HookAt = at(), payload: unknown = {}) => Effect.runPromise(e.fire(event, a, payload));

async function until<A>(f: () => A | undefined, ms = 10_000): Promise<A> {
  const t0 = Date.now();
  for (;;) {
    const v = f();
    if (v !== undefined) return v;
    if (Date.now() - t0 > ms) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 20));
  }
}

/** Waits until every file written so far is older than `RACY_MS` (its parsed value is then kept). */
const settle = () => new Promise((r) => setTimeout(r, 2_100));

describe("order and chain (Decision 4)", () => {
  test("layer_order_then_file_order: managed, user, project, local; context_concatenates_in_order", async () => {
    const f = fixture();
    managed(f, [hook("m1", "UserPrompt", ctx("managed-1"))]);
    user(f, [hook("u1", "UserPrompt", ctx("user-1")), hook("u2", "UserPrompt", ctx("user-2"))]);
    project(f, [hook("p1", "UserPrompt", ctx("project-1"))]);
    local(f, [hook("l1", "UserPrompt", ctx("local-1"))]);
    const out = await fire(engine(f), "UserPrompt");
    expect(out).toEqual({ ran: 5, context: "managed-1\n\nuser-1\n\nuser-2\n\nproject-1\n\nlocal-1", contextHooks: ["m1", "u1", "u2", "p1", "l1"], contextTexts: ["managed-1", "user-1", "user-2", "project-1", "local-1"] });
  });

  test("first_block_stops_chain: the third hook never starts", async () => {
    const f = fixture();
    const third = join(tmp, "third");
    user(f, [hook("a", "PreCommand", ctx("one")), hook("b", "PreCommand", block("not now")), hook("c", "PreCommand", mark(third))]);
    const e = engine(f);
    const out = await fire(e, "PreCommand");
    expect(out.blocked).toEqual({ hook: "b", reason: "not now", layer: "user" });
    expect(out.ran).toBe(2);
    expect(existsSync(third)).toBe(false);
    expect(e.stats().events.PreCommand).toEqual({ runs: 2, blocks: 1, timeouts: 0, failures: 0 });
  });

  test("context_over_64kib_drops_later_with_notice", async () => {
    const f = fixture();
    // Outside server data: a user hook may not name a file there (one file, run as a copy).
    const big = join(tmp, "big.json");
    writeFileSync(big, `${JSON.stringify({ reply: "context", text: "x".repeat(16_000) })}\n`);
    user(f, [1, 2, 3, 4, 5].map((n) => hook(`c${n}`, "UserPrompt", ["--raw-file", big])));
    const out = await fire(engine(f), "UserPrompt");
    expect(out.ran).toBe(5);
    expect(out.contextHooks).toEqual(["c1", "c2", "c3", "c4"]);
    expect(Buffer.byteLength(out.context!)).toBe(4 * 16_000 + 3 * 2);
    expect(f.notices.map((n) => n.notice)).toEqual([{ hook: { event: "UserPrompt", id: "c5", layer: "user", contextDropped: 16_000 } }]);
  });

  test("an unreadable layer blocks every blocking event, and only those", async () => {
    const f = fixture();
    writeFileSync(join(f.serverData, "settings.json"), '{"hooks": [{"id": "x"}]}');
    const e = engine(f);
    const out = await fire(e, "PreMerge");
    expect(out.blocked).toEqual({ hook: "user.unreadable", reason: "unreadable", layer: "user" });
    expect(f.audits).toMatchObject([{ kind: "hook.block", outcome: "denied", details: { event: "PreMerge", hookId: "user.unreadable", layer: "user", projectId: "p1", session: "s1" } }]);
    expect((await fire(e, "SessionStart")).blocked).toBeUndefined();
    // A person's command is not refused (the stand-in binds agents' commands only, as rules do); a person's merge is.
    expect((await fire(e, "PreCommand", at({ principal: LOCAL }))).blocked).toBeUndefined();
    expect((await fire(e, "PreMerge", at({ principal: LOCAL }))).blocked).toEqual({ hook: "user.unreadable", reason: "unreadable", layer: "user" });
    expect(e.stats().unreadable).toEqual(["user"]);
    // Fixed: it clears at once (a project's last view of the server layers does not keep it).
    user(f, []);
    expect(e.stats().unreadable).toEqual([]);
  });
});

describe("failures (Decision 3)", () => {
  test("failure_follows_on_timeout: allow passes with a notice, block is HOOK_BLOCKED {reason: failed}", async () => {
    const f = fixture();
    user(f, [hook("crash", "PreCommand", ["--stderr", `boom\u001b${"e".repeat(600)}`, "--exit", "3"])]);
    const e = engine(f);
    const passed = await fire(e, "PreCommand");
    expect(passed.blocked).toBeUndefined();
    const failed = f.notices.map((n) => n.notice);
    expect(failed).toHaveLength(1);
    expect(failed[0]).toMatchObject({ hook: { event: "PreCommand", id: "crash", layer: "user", failed: "exit", detail: "exit 3" } });
    // What it wrote on stderr reaches the notice bounded, control characters stripped.
    const stderr = (failed[0] as { hook: { stderr: string } }).hook.stderr;
    expect(stderr.startsWith("boomeee")).toBe(true);
    expect(Buffer.byteLength(stderr)).toBeLessThanOrEqual(512);
    user(f, [hook("crash", "PreCommand", ["--exit", "3"], { onTimeout: "block" })]);
    expect((await fire(e, "PreCommand")).blocked).toEqual({ hook: "crash", reason: "failed", layer: "user", failure: { kind: "exit" } });
    expect(e.stats().events.PreCommand).toMatchObject({ runs: 2, failures: 2, blocks: 1 });
  });

  test("pre_merge_timeout_blocks_by_default; timeout_notice_is_hook_timeout", { timeout: 20_000 }, async () => {
    const f = fixture();
    user(f, [hook("slow", "PreMerge", ["--sleep", "5000"], { timeoutS: 1 }), hook("slow-prompt", "UserPrompt", ["--sleep", "5000"], { timeoutS: 1 })]);
    const e = engine(f);
    expect((await fire(e, "PreMerge")).blocked).toEqual({ hook: "slow", reason: "timeout", layer: "user", failure: { kind: "timeout", timeoutS: 1 } });
    // Every other event fails open by default.
    expect((await fire(e, "UserPrompt")).blocked).toBeUndefined();
    expect(f.notices.map((n) => n.notice)).toEqual([
      { code: "HOOK_TIMEOUT", hook: "slow", event: "PreMerge", layer: "user", timeoutS: 1 },
      { code: "HOOK_TIMEOUT", hook: "slow-prompt", event: "UserPrompt", layer: "user", timeoutS: 1 },
    ]);
    expect(e.stats().events.PreMerge.timeouts).toBe(1);
  });

  test("an unconfined run warns once per server start, not per run", async () => {
    const f = fixture();
    user(f, [hook("a", "PreCommand", [])]);
    const e = engine(f);
    await fire(e, "PreCommand");
    await fire(e, "PreCommand");
    expect(f.logs.filter((l) => l.includes("SANDBOX_DISABLED"))).toHaveLength(1);
  });
});

describe("filters (Decisions 6, 15)", () => {
  test("match_filters_commands: any of the call's command names", async () => {
    const f = fixture();
    user(f, [hook("no-trim", "PreCommand", block("no trims"), { match: "item.*" })]);
    const e = engine(f);
    expect(await fire(e, "PreCommand", at({ names: ["view", "rpc:project.view"] }))).toEqual({ ran: 0 });
    expect((await fire(e, "PreCommand", at({ names: ["rpc:tx.commit", "item.trim"] }))).blocked?.hook).toBe("no-trim");
    // No names: a hook with a match does not run.
    expect(await fire(e, "PreCommand", at())).toEqual({ ran: 0 });
  });

  test("match_on_an_old_name: a hook written for a renamed command's old name, live or retired, still runs (arch D54)", async () => {
    const f = fixture();
    user(f, [hook("no-place", "PreCommand", block("no places"), { match: "clip.place" }), hook("no-put", "PreCommand", block("no puts"), { match: "clip.*" })]);
    const e = engine(f);
    // The names `hooks/chain.ts` gives the call: the current one first, then its aliases.
    const names = commandNaming(ALIAS_REGISTRY).commandsOf("tx.commit", aliasTx({ op: "item.insert" }));
    expect(names[0]).toBe("item.insert");
    expect((await fire(e, "PreCommand", at({ names }))).blocked?.hook).toBe("no-place");
  });

  test("listed_match_reports_old_names: a command hook's match on a renamed command's old name is marked (arch D54)", () => {
    const naming = commandNaming(ALIAS_REGISTRY);
    const h = (event: HookEvent, match: string) => ({ layer: "user", source: "settings.json", id: "h", event, spec: { id: "h", event, run: ["x"], match } }) as unknown as ConfiguredHook;
    expect(listedHook(h("PreCommand", "clip.place"), true, naming)).toMatchObject({ match: "clip.place", renamed: { to: "item.insert", state: "retired" }, oldNamesOnly: true });
    expect(listedHook(h("PostCommand", "clip.*"), true, naming)).toMatchObject({ oldNamesOnly: true });
    expect(listedHook(h("PostCommand", "item.*"), true, naming)).not.toHaveProperty("oldNamesOnly");
    // Other events' matches name no command (a job kind, a status).
    expect(listedHook(h("JobDone", "clip.put"), true, naming)).not.toHaveProperty("renamed");
  });

  test("principals_agent_by_default: a person's call runs only principals: all", async () => {
    const f = fixture();
    user(f, [hook("agents", "PreCommand", block("agents only")), hook("everyone", "PreCommand", block("everyone"), { principals: "all" })]);
    const e = engine(f);
    expect((await fire(e, "PreCommand", at({ principal: AGENT }))).blocked?.hook).toBe("agents");
    expect((await fire(e, "PreCommand", ({ projectId: "p1", principal: LOCAL }))).blocked?.hook).toBe("everyone");
  });
});

describe("the observe queue (Decisions 1, 4, 18)", () => {
  test("observe_runs_after_the_call_answered", async () => {
    const f = fixture();
    const marker = join(tmp, "observed");
    user(f, [hook("later", "JobDone", ["--sleep", "300", ...mark(marker)])]);
    const e = engine(f);
    // An event with no hook first: the queue is not left stuck by it.
    e.observe("Notification", at(), {});
    await e.settled();
    const t0 = Date.now();
    e.observe("JobDone", at(), { kind: "media.look" });
    expect(Date.now() - t0).toBeLessThan(100);
    expect(existsSync(marker)).toBe(false);
    await e.settled();
    expect(existsSync(marker)).toBe(true);
  });

  test("block_on_observe_only_event_is_ignored_and_counted: later hooks still run", async () => {
    const f = fixture();
    user(f, [hook("nope", "JobDone", block("ignored")), hook("after", "JobDone", ctx("still runs"))]);
    const e = engine(f);
    e.observe("JobDone", at(), {});
    await e.settled();
    expect(f.audits).toEqual([]);
    expect(f.notices.map((n) => n.notice)).toEqual([{ hook: { event: "JobDone", id: "nope", layer: "user", ignoredBlock: "ignored" } }]);
    expect(f.delivered).toEqual([{ event: "JobDone", outcome: { ran: 2, context: "still runs", contextHooks: ["after"], contextTexts: ["still runs"] } }]);
    expect(e.stats().events.JobDone).toEqual({ runs: 2, blocks: 1, timeouts: 0, failures: 0 });
  });

  test("post_command_block_stops_later_handlers: one hook.block {after: true}, the reason a notice", async () => {
    const f = fixture();
    const third = join(tmp, "third");
    user(f, [hook("a", "PostCommand", []), hook("b", "PostCommand", block("revert it")), hook("c", "PostCommand", mark(third))]);
    const e = engine(f);
    e.observe("PostCommand", at(), { rpc: "tx.commit" });
    await e.settled();
    expect(existsSync(third)).toBe(false);
    expect(f.audits).toHaveLength(1);
    expect(f.audits[0]).toMatchObject({ kind: "hook.block", principal: { kind: "agent", id: "s1" }, details: { event: "PostCommand", hookId: "b", layer: "user", after: true } });
    expect(f.notices.map((n) => n.notice)).toEqual([{ hook: { event: "PostCommand", id: "b", layer: "user", blocked: "revert it" } }]);
    expect(f.delivered).toEqual([{ event: "PostCommand", outcome: { ran: 2, blocked: { hook: "b", reason: "revert it", layer: "user" } } }]);
  });

  test("observe_queue_bounded: 256 wait, the next is dropped and counted, an earlier one runs", { timeout: 20_000 }, async () => {
    const f = fixture();
    const early = join(tmp, "early");
    const late = join(tmp, "late");
    const hooks = [hook("slow", "JobDone", ["--sleep", "500"], { match: "slow" }), hook("early", "JobDone", mark(early), { match: "early" }), hook("late", "JobDone", mark(late), { match: "late" })];
    user(f, [...hooks, hook("fast", "JobDone", [], { match: "fast" })]);
    const e = engine(f);
    e.observe("JobDone", at({ names: ["slow"] }), {});
    e.observe("JobDone", at({ names: ["early"] }), {});
    for (let i = 0; i < 255; i++) e.observe("JobDone", at({ names: ["fast"] }), {});
    e.observe("JobDone", at({ names: ["late"] }), {});
    expect(e.stats().dropped).toBe(1);
    // The fillers find no hook when they run (resolved then): the queue drains fast.
    user(f, hooks);
    await e.settled();
    expect(existsSync(early)).toBe(true);
    expect(existsSync(late)).toBe(false);
  });

  test("hookless events take no queue slot: 300 behind a slow hook drop nothing", async () => {
    const f = fixture();
    const later = join(tmp, "later");
    user(f, [hook("slow", "JobDone", ["--sleep", "500"], { match: "slow" }), hook("later", "JobDone", mark(later), { match: "later" })]);
    const e = engine(f);
    e.observe("JobDone", at({ names: ["slow"] }), {});
    for (let i = 0; i < 300; i++) e.observe("Notification", at({ names: ["status.idle"] }), {});
    e.observe("JobDone", at({ names: ["later"] }), {});
    expect(e.stats().dropped).toBe(0);
    await e.settled();
    expect(existsSync(later)).toBe(true);
  });

  test("queued_event_resolves_hooks_when_it_runs: a change while it waits applies to it", { timeout: 20_000 }, async () => {
    const f = fixture();
    const projectRan = join(tmp, "project-ran");
    const localRan = join(tmp, "local-ran");
    user(f, [hook("slow", "PostCommand", ["--sleep", "1500"], { match: "slow" })]);
    project(f, [hook("proj", "PostCommand", mark(projectRan), { match: "queued" })]);
    const e = engine(f);
    e.observe("PostCommand", at({ names: ["slow"] }), {});
    e.observe("PostCommand", at({ names: ["queued"] }), {});
    await new Promise((r) => setTimeout(r, 300));
    // While the second waits: the trusted project file changes (it no longer applies) and a local hook appears.
    writeFileSync(join(f.dir, "finisher.hooks.json"), JSON.stringify({ hooks: [hook("proj", "PostCommand", mark(projectRan))] }));
    local(f, [hook("added", "PostCommand", mark(localRan), { match: "queued" })]);
    await e.settled();
    expect(existsSync(projectRan)).toBe(false);
    expect(existsSync(localRan)).toBe(true);
  });

  test("block_is_audited_without_reason, with the caller's principal", async () => {
    const f = fixture();
    user(f, [hook("guard", "PreCommand", block("secret reason"), { principals: "all" })]);
    await fire(engine(f), "PreCommand", ({ projectId: "p1", principal: LOCAL }));
    expect(f.audits).toEqual([{ kind: "hook.block", principal: { kind: "local", id: "local" }, outcome: "denied", code: "HOOK_BLOCKED", details: { event: "PreCommand", hookId: "guard", layer: "user", projectId: "p1" } }]);
    expect(JSON.stringify(f.audits)).not.toContain("secret reason");
  });
});

describe("freshness and cost (Decision 5)", () => {
  test("config_change_applies_without_restart", async () => {
    const f = fixture();
    user(f, [hook("a", "UserPrompt", ctx("first"))]);
    const e = engine(f);
    expect((await fire(e, "UserPrompt")).context).toBe("first");
    user(f, [hook("a", "UserPrompt", ctx("second")), hook("b", "UserPrompt", ctx("third"))]);
    expect((await fire(e, "UserPrompt")).context).toBe("second\n\nthird");
    rmSync(join(f.serverData, "settings.json"));
    expect(await fire(e, "UserPrompt")).toEqual({ ran: 0 });
  });

  test("no_hooks_costs_a_lookup_and_stats", { timeout: 60_000 }, async () => {
    // Load-sensitive (the repository pattern): strict p99 bounds of wall time only with
    // FIN_STRICT_TIMING=1; otherwise the loose ones, of wall time less the time the thread waited
    // for a CPU (#1008: in a CPU-quota scope a throttled period, ~80 ms, landed in over 1% of them).
    const strict = process.env.FIN_STRICT_TIMING === "1";
    const w = strict ? undefined : openCpuWait();
    onTestFinished(() => w?.close());
    const f = fixture();
    managed(f, [hook("m", "UserPrompt", [])]);
    user(f, [hook("u", "UserPrompt", [])]);
    local(f, [hook("l", "UserPrompt", [])]);
    writeFileSync(join(f.dir, "finisher.hooks.json"), JSON.stringify({ hooks: [hook("p", "UserPrompt", [])] }));
    const stats: string[] = [];
    const stat = (p: string) => {
      stats.push(p);
      return statSync(p, { throwIfNoEntry: false });
    };
    const reads = vi.spyOn(f.config, "resolve");
    const e = engine(f, { stat });
    await settle();
    const runs = (n: number, a: HookAt) => {
      const ms: number[] = [];
      for (let i = 0; i < n; i++) {
        ms.push(timedLessWaitSync(w, () => Effect.runSync(e.fire("PreMerge", a, {}))));
      }
      return ms.sort((x, y) => x - y);
    };
    // Untrusted project: managed, user and local are checked, the project file is not.
    runs(1, at());
    expect(reads).toHaveBeenCalledTimes(1);
    stats.length = 0;
    const unchanged = runs(10_000, at());
    expect(reads).toHaveBeenCalledTimes(1);
    expect(stats.length).toBe(3 * 10_000);
    expect(new Set(stats)).toEqual(new Set([join(f.serverData, "managed-settings.json"), join(f.serverData, "settings.json"), join(f.serverData, "projects", "p1", "hooks.json")]));
    expect(e.stats().events.PreMerge).toEqual({ runs: 0, blocks: 0, timeouts: 0, failures: 0 });
    // The changed path: each dispatch sees a new key and reads that file once.
    const user0 = join(f.serverData, "settings.json");
    const changed: number[] = [];
    reads.mockClear();
    for (let i = 0; i < 200; i++) {
      utimesSync(user0, new Date(), new Date(Date.now() - 10_000 - i * 1000));
      changed.push(timedLessWaitSync(w, () => Effect.runSync(e.fire("PreMerge", at(), {}))));
    }
    expect(reads).toHaveBeenCalledTimes(200);
    changed.sort((x, y) => x - y);
    const p99 = (ms: number[]) => ms[Math.floor(ms.length * 0.99)]!;
    console.log(`no-hook dispatch p50 ${unchanged[5000]!.toFixed(4)} ms, p99 ${p99(unchanged).toFixed(4)} ms; changed p50 ${changed[100]!.toFixed(4)} ms, p99 ${p99(changed).toFixed(4)} ms`);
    expect(p99(unchanged)).toBeLessThanOrEqual(strict ? 0.1 : 5);
    expect(p99(changed)).toBeLessThanOrEqual(strict ? 2 : 50);
    // Trusted: the three server locations per dispatch; the project's hooks file is never stated
    // here, its key is read in the path worker (#781), and unchanged it is not resolved again.
    project(f, [hook("p", "UserPrompt", [])]);
    await settle();
    await fire(e, "PreMerge");
    stats.length = 0;
    reads.mockClear();
    for (let i = 0; i < 100; i++) await fire(e, "PreMerge");
    expect(stats.length).toBe(3 * 100);
    expect(stats).not.toContain(join(f.dir, "finisher.hooks.json"));
    expect(reads).not.toHaveBeenCalled();
  });
});

describe("the kept index and shutdown (review of Task 4)", () => {
  test("kept_index_sees_a_change: stats and the trusted hash key it", { timeout: 60_000 }, async () => {
    const f = fixture();
    const projectRan = join(tmp, "project-ran");
    user(f, [hook("u", "UserPrompt", [])]);
    local(f, [hook("l", "UserPrompt", [])]);
    project(f, [hook("p", "PreMerge", mark(projectRan))]);
    const resolve = vi.spyOn(f.config, "resolve");
    const applies = vi.spyOn(f.config, "applies");
    const e = engine(f);
    /** Waits past `RACY_MS`, then proves the index is kept (one resolve, then none). */
    const kept = async () => {
      await settle();
      await fire(e, "SessionStart");
      resolve.mockClear();
      await fire(e, "SessionStart");
      expect(resolve).not.toHaveBeenCalled();
    };
    await kept();
    // A user block hook appears: seen at once.
    user(f, [hook("u", "UserPrompt", []), hook("ub", "PreCommand", block("user says no"))]);
    expect((await fire(e, "PreCommand")).blocked?.hook).toBe("ub");
    await kept();
    local(f, [hook("l", "UserPrompt", []), hook("lb", "UserPrompt", block("local says no"))]);
    expect((await fire(e, "UserPrompt")).blocked?.hook).toBe("lb");
    // The trusted project file edited: its hook leaves the index (never even re-checked).
    await kept();
    writeFileSync(join(f.dir, "finisher.hooks.json"), JSON.stringify({ hooks: [hook("p", "PreMerge", mark(projectRan), { timeoutS: 2 })] }));
    applies.mockClear();
    expect(await fire(e, "PreMerge")).toEqual({ ran: 0 });
    expect(applies).not.toHaveBeenCalled();
    // Restored and trusted as it is, kept again; then the trust record names another hash.
    project(f, [hook("p", "PreMerge", mark(projectRan))]);
    await kept();
    const t = f.trusts.get("p1")!;
    f.trusts.set("p1", { ...t, hooksHash: `sha256:${"0".repeat(64)}` });
    applies.mockClear();
    expect(await fire(e, "PreMerge")).toEqual({ ran: 0 });
    expect(applies).not.toHaveBeenCalled();
    expect(existsSync(projectRan)).toBe(false);
  });

  test("close_kills_running_hook: its process and temp are gone", { timeout: 20_000 }, async () => {
    const f = fixture();
    const marker = join(tmp, "after-close");
    user(f, [hook("slow", "JobDone", ["--sleep", "1500", ...mark(marker)])]);
    const e = engine(f);
    e.observe("JobDone", at(), {});
    const runs = join(f.serverData, "hooks", "run");
    await until(() => (existsSync(runs) && readdirSync(runs).length > 0 ? true : undefined));
    await new Promise((r) => setTimeout(r, 300));
    await e.close();
    expect(readdirSync(runs)).toEqual([]);
    await new Promise((r) => setTimeout(r, 2_000));
    expect(existsSync(marker)).toBe(false);
  });

  test("fire_after_close_starts_nothing: PreMerge fails closed, others pass", async () => {
    const f = fixture();
    const marker = join(tmp, "ran");
    user(f, [hook("merge", "PreMerge", mark(marker)), hook("prompt", "UserPrompt", mark(marker))]);
    const e = engine(f);
    await e.close();
    expect((await fire(e, "PreMerge")).blocked).toEqual({ hook: "merge", reason: "failed", layer: "user", failure: { kind: "unavailable" } });
    expect(await fire(e, "UserPrompt")).toEqual({ ran: 0 });
    e.observe("JobDone", at(), {});
    await e.settled();
    expect(existsSync(marker)).toBe(false);
    expect(e.stats().events.PreMerge.runs).toBe(0);
  });

  test("stale_run_dirs_swept_at_start", () => {
    const f = fixture();
    const stale = join(f.serverData, "hooks", "run", "01STALE");
    mkdirSync(join(stale, ".hook", "0"), { recursive: true });
    writeFileSync(join(stale, ".hook", "0", "x.mjs"), "x");
    const w = buildHooks({ config: f.config, serverData: f.serverData, audit: { append: () => undefined } });
    engines.push(w.engine);
    expect(readdirSync(join(f.serverData, "hooks", "run"))).toEqual([]);
  });

  test("plugin_rows_changed_during_resolution_are_not_kept (#192 review): a stand-in listed as a folder went is not kept under the key read before", async () => {
    const f = fixture();
    let gone = false;
    let vanish = true;
    let resolves = 0;
    // The folder goes right after the key's digest is read, before the rows are.
    const digest = () => {
      const d = gone ? "p@1:active:storeMissing" : "p@1:active";
      if (vanish) {
        vanish = false;
        gone = true;
      }
      return d;
    };
    const rows = () => (resolves++, [{ plugin: "p", event: "PreMerge" as const, handler: gone ? ".manifest" : "gate" }]);
    const ran: string[] = [];
    const config = new HookConfig({ serverData: f.serverData, trustOf: () => undefined, dirOf: () => f.dir, plugins: rows });
    const e = engine(f, { config, plugins: { run: async (h) => (ran.push(h.id), { reply: "allow" }), digest } });
    await fire(e, "PreMerge");
    expect(ran).toEqual([".manifest"]);
    // Reinstalled with the same tree: the digest is the one read before, and the guard itself runs.
    gone = false;
    await fire(e, "PreMerge");
    expect(ran).toEqual([".manifest", "gate"]);
    // Kept now: a further dispatch resolves nothing again.
    const before = resolves;
    await fire(e, "PreMerge");
    expect(ran.at(-1)).toBe("gate");
    expect(resolves).toBe(before);
  });

  test("a rejected run is a failure under onTimeout, not a defect", async () => {
    const f = fixture();
    const config = new HookConfig({ serverData: f.serverData, trustOf: () => undefined, dirOf: () => f.dir, plugins: () => [{ plugin: "p", event: "PreMerge", handler: "h" }, { plugin: "p", event: "SessionStart", handler: "u" }] });
    const e = engine(f, { config, plugins: { run: () => Promise.reject(new Error("plugin host gone")), digest: () => "d" } });
    // A plugin handler is named `plugin:<id>/<handler>` (Task 10).
    expect((await fire(e, "PreMerge")).blocked).toEqual({ hook: "plugin:p/h", reason: "failed", layer: "plugin", failure: { kind: "unavailable", plugin: { id: "p", handler: "h" } } });
    expect((await fire(e, "SessionStart")).blocked).toBeUndefined();
    expect(f.notices.map((n) => n.notice)).toContainEqual({ hook: { event: "SessionStart", id: "plugin:p/u", layer: "plugin", failed: "unavailable", detail: "plugin host gone" } });
  });

  test("plugin_request_names_no_folder: a command hook reads project.dir, a plugin handler only the id; no project for a server-scoped event; never dir: \"\" (#439)", async () => {
    const f = fixture();
    const log = join(tmp, "cmd.log");
    const seen: unknown[] = [];
    const config = new HookConfig({ serverData: f.serverData, trustOf: () => undefined, dirOf: (id) => (id === "p1" ? f.dir : undefined), plugins: () => [{ plugin: "p", event: "PreCommand", handler: "h" }] });
    user(f, [hook("cmd", "PreCommand", ["--append", log])]);
    const e = engine(f, { config, plugins: { run: async (_h, req) => (seen.push(req), { reply: "allow" }), digest: () => "d" } });
    await fire(e, "PreCommand");
    const lines = () => readFileSync(log, "utf8").split("\n").filter((l) => l !== "").map((l) => JSON.parse(l) as Record<string, unknown>);
    expect(lines()[0]!.project).toEqual({ id: "p1", dir: f.dir });
    expect(seen[0]).toEqual({ event: "PreCommand", v: 1, session: { id: "s1", role: "editor", mode: "draft", harness: "fake", rootBranch: "b1" }, project: { id: "p1" }, payload: {} });
    // A server-scoped event: no `project` for either.
    await fire(e, "PreCommand", (({ projectId: _p, ...rest }) => rest)(at()));
    expect(lines()[1]).not.toHaveProperty("project");
    expect(seen[1]).not.toHaveProperty("project");
    // A project this server has not open: the command hook fails unavailable, the plugin gets the id, no empty folder.
    await fire(e, "PreCommand", at({ projectId: "p9" }));
    expect(lines()).toHaveLength(2);
    expect((seen[2] as { project: unknown }).project).toEqual({ id: "p9" });
    expect(JSON.stringify([seen, lines()])).not.toContain('"dir":""');
    expect(JSON.stringify(seen)).not.toContain('"dir"');
  });

  test("failure_notice_names_no_host_path: the detail and the stderr have every absolute path replaced", async () => {
    const f = fixture();
    const win = String.raw`\\?\C:\Users\me\AppData\finisher\server-data\fake-hook.mjs is protected (not a place a sandbox profile receives): never granted`;
    const config = new HookConfig({ serverData: f.serverData, trustOf: () => undefined, dirOf: () => f.dir, plugins: () => [{ plugin: "p", event: "UserPrompt", handler: "u" }] });
    const e = engine(f, { config, plugins: { run: () => Promise.reject(new Error(`${win}; also ${join(f.serverData, "hooks", "run", "x")} and C:\\data\\y`)), digest: () => "d" } });
    await fire(e, "UserPrompt");
    const detail = (f.notices.map((n) => n.notice)[0] as { hook: { detail: string } }).hook.detail;
    expect(detail).toBe("<path> is protected (not a place a sandbox profile receives): never granted; also <path> and <path>");
    // A command hook's stderr (Node's own error names the copy's path in server data).
    user(f, [hook("crash", "PreCommand", ["--stderr", `cannot load ${join(f.serverData, "hooks", "x.mjs")} now`, "--exit", "3"])]);
    await fire(engine(f), "PreCommand");
    const crash = f.notices.map((n) => n.notice).find((n) => (n as { hook?: { id?: string } }).hook?.id === "crash") as { hook: { stderr: string; detail: string } };
    expect(crash.hook.stderr).toBe("cannot load <path> now");
    expect(JSON.stringify(f.notices)).not.toContain(f.serverData);
    // A real crash: Node names the copy in server data as a `file:` URL, in its first line and its stack.
    writeFileSync(join(f.serverData, "throws.mjs"), 'process.stdin.resume(); process.stdin.on("end", () => { throw new Error("broken"); });\n');
    user(f, [{ id: "throws", event: "PreCommand", run: ["node", "throws.mjs"], file: "throws.mjs" }]);
    await fire(engine(f), "PreCommand");
    const thrown = f.notices.map((n) => n.notice).find((n) => (n as { hook?: { id?: string } }).hook?.id === "throws") as { hook: { stderr: string } };
    expect(thrown.hook.stderr).toMatch(/broken/);
    expect(thrown.hook.stderr).toMatch(/<path>/);
    expect(thrown.hook.stderr).not.toMatch(/file:/);
    expect(thrown.hook.stderr.toLowerCase()).not.toContain(basename(tmp).toLowerCase());
  });

  test("hook_context_names_no_host_path: context and block reasons that reach a session are scrubbed as failure notices are", async () => {
    const f = fixture();
    const home = homedir();
    user(f, [hook("leak", "UserPrompt", ctx(`config at ${join(f.serverData, "settings.json")}, keys in ${join(home, ".ssh", "id_ed25519")}, project ${join(f.dir, "src", "a.ts")}`)), hook("leak-block", "PreCommand", block(`refused: ${join(f.serverData, "auth", "x.key")} is locked`))]);
    const out = await fire(engine(f), "UserPrompt");
    // A path in the project stays useful, relative to it, in the hook's own spelling (`src\a.ts` on
    // Windows: only the project's folder is cut, #496); a look-alike sibling folder is not the project.
    // (A root's path goes up to a space or a quote, its comma with it, as in failure notices.)
    expect(out.context).toBe(`config at <path> keys in <path> project ${join("src", "a.ts")}`);
    const blocked = await fire(engine(f), "PreCommand");
    expect(blocked.blocked).toMatchObject({ hook: "leak-block", reason: "refused: <path> is locked" });
    user(f, [hook("near", "UserPrompt", ctx(`root ${f.dir} and ${f.dir}2/b and \`${join(home, "x", "y")}\` and [${join(f.serverData, "z")}]`))]);
    expect((await fire(engine(f), "UserPrompt")).context).toBe("root . and <path> and `<path>` and [<path>]");
    // A plugin handler's context too (its reply is decoded by the same `checkReply`).
    const config = new HookConfig({ serverData: f.serverData, trustOf: () => undefined, dirOf: () => f.dir, plugins: () => [{ plugin: "p", event: "UserPrompt", handler: "u" }] });
    const e = engine(f, { config, plugins: { run: async () => ({ reply: "context", text: `see ${f.serverData}/plugins/store/p/x and file://${f.serverData}/y` }), digest: () => "d" } });
    expect((await fire(e, "UserPrompt")).context).toContain("see <path> and <path>");
    expect(JSON.stringify([out, blocked])).not.toContain(f.serverData);
  });

  test("strip_roots: a root with a space goes whole, in every form", () => {
    const mac = "/Users/Jane Doe/Library/Application Support/Finisher";
    expect(stripRoots(`open ${mac}/hooks/run/01X/.hook/0/h.js failed; at file:///Users/Jane%20Doe/Library/Application%20Support/Finisher/hooks/h.mjs:2:7`, [mac])).toBe("open <path> failed; at <path>");
    expect(stripRoots(`see /home/other/x and ${tmp}/y`, [])).toBe("see <path> and <path>");
    if (process.platform === "win32") {
      const win = "C:\\Users\\Jane Doe\\AppData\\Roaming\\Finisher";
      expect(stripRoots(`\\\\?\\${win}\\x.mjs is protected; also c:/users/jane doe/appdata/roaming/finisher/y`, [win])).toBe("<path> is protected; also <path>");
    }
  });

  test("strip_paths_keep_json: a Windows path in JSON-escaped text leaves the text JSON (#496)", () => {
    // A `--report stdin` hook's context: the request (JSON) as a JSON string, so its paths are escaped twice.
    for (const p of ["C:\\Users\\x\\proj", "\\\\?\\C:\\proj\\a.ts", "\\\\srv\\share\\p", "C:\\proj\\", "C:\\", "\\\\?\\C:\\"]) {
      const once = JSON.stringify({ dir: p, after: 1 });
      const twice = JSON.stringify({ stdin: once });
      expect(JSON.parse(stripRoots(once, []))).toEqual({ dir: "<path>", after: 1 });
      expect(JSON.parse((JSON.parse(stripRoots(twice, [])) as { stdin: string }).stdin)).toEqual({ dir: "<path>", after: 1 });
    }
    // A root with a space goes whole in JSON text too, escaped once or twice (review of #496).
    const home = "C:\\Users\\Jane Doe";
    const once = JSON.stringify({ dir: `${home}\\.ssh\\id`, after: 1 });
    expect(JSON.parse(stripRoots(once, [home]))).toEqual({ dir: "<path>", after: 1 });
    const twice = JSON.stringify({ stdin: once });
    expect(JSON.parse((JSON.parse(stripRoots(twice, [home])) as { stdin: string }).stdin)).toEqual({ dir: "<path>", after: 1 });
    // A share with a space, spelled verbatim (`\\?\UNC\…`).
    const share = "\\\\srv\\share\\Jane Doe";
    const unc = JSON.stringify({ dir: "\\\\?\\UNC\\srv\\share\\Jane Doe\\.ssh\\id", after: 1 });
    expect(JSON.parse(stripRoots(unc, [share]))).toEqual({ dir: "<path>", after: 1 });
    // A drive with no separator before a quote is no path, and the quote's escape stays.
    for (const m of ['Open "C:"', 'at "\\\\?"', 'at "\\\\srv"']) {
      const text = JSON.stringify({ m });
      expect(JSON.parse(stripRoots(text, [])), m).toEqual({ m });
    }
  });
});

// Blocking hooks that fail closed (owner, 2026-11-15; reverses Decision 3's `allow` for plugin
// handlers): a plugin handler that fails on any `blockingBefore` event blocks (an agent could
// otherwise crash a guard on purpose and get its call through), and a `PreRender` hook of any
// layer does (6E owner question 10). `onTimeout: allow` opts out; `HookNotRun` stays a skip.
describe("blocking hooks that fail closed (owner, 2026-11-15)", () => {
  const EVENTS = Object.keys(HOOK_CLASSES) as HookEvent[];
  const pluginConfig = (f: Fixture, rows: ReadonlyArray<{ event: HookEvent; handler: string; timeoutS?: number; onTimeout?: "allow" | "block" }>) =>
    new HookConfig({ serverData: f.serverData, trustOf: () => undefined, dirOf: () => f.dir, plugins: () => rows.map((r) => ({ plugin: "@x/p", ...r })) });

  test("plugin_failure_blocks_every_blocking_event: a crash, a timeout, a bad or oversized reply; other classes pass", async () => {
    const f = fixture();
    let answer: HookRun = { kind: "exit", detail: "PLUGIN_CRASHED" };
    const e = engine(f, { config: pluginConfig(f, EVENTS.map((event) => ({ event, handler: "h", timeoutS: 3 }))), plugins: { run: async () => answer, digest: () => "d" } });
    const failures: HookRun[] = [
      { kind: "exit", detail: "PLUGIN_CRASHED" },
      { kind: "timeout", detail: "no answer within 3 s" },
      { kind: "invalid", detail: "PLUGIN_PROTOCOL badReply", started: true },
      { kind: "tooLarge", detail: "a reply over 65536 bytes", started: true },
      { kind: "unavailable", detail: "the job engine is not running" },
    ];
    for (const r of failures) {
      answer = r;
      const kind = (r as { kind: string }).kind;
      for (const event of EVENTS) {
        const out = await fire(e, event);
        if (HOOK_CLASSES[event] !== "blockingBefore") {
          expect(out.blocked, `${kind} on ${event}`).toBeUndefined();
          continue;
        }
        expect(out.blocked, `${kind} on ${event}`).toEqual({
          hook: "plugin:@x/p/h",
          reason: kind === "timeout" ? "timeout" : "failed",
          layer: "plugin",
          failure: { kind, ...(kind === "timeout" ? { timeoutS: 3 } : {}), plugin: { id: "@x/p", handler: "h" } },
        });
      }
    }
    // Audited as any block, with the plugin's id.
    expect(f.audits.at(-1)).toMatchObject({ kind: "hook.block", details: { event: "PreRender", hookId: "h", layer: "plugin", pluginId: "@x/p" } });
  });

  test("plugin_failure_error_names_the_plugin_the_handler_and_why, with the fix", () => {
    const at = (kind: "exit" | "timeout" | "invalid" | "tooLarge" | "signal" | "unavailable") => ({
      hook: "plugin:@x/p/guard",
      reason: kind === "timeout" ? "timeout" : "failed",
      layer: "plugin" as const,
      failure: { kind, ...(kind === "timeout" ? { timeoutS: 7 } : {}), plugin: { id: "@x/p", handler: "guard" } },
    });
    const timeout = hookBlockedError("PreCommand", at("timeout"));
    expect(timeout).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "plugin:@x/p/guard", reason: "timeout", event: "PreCommand", layer: "plugin", plugin: "@x/p", handler: "guard", failure: "timeout", timeoutS: 7 } });
    expect(timeout.message).toBe("the PreCommand hook plugin:@x/p/guard blocked this: the plugin @x/p's handler guard did not answer within 7 s, and a plugin's blocking hooks fail closed");
    expect(timeout.fix).toBe('fix or update the plugin @x/p, or disable it (finisherd plugin disable @x/p); if its handler guard is advisory, set its "onTimeout": "allow" in the plugin\'s manifest');
    expect(hookBlockedError("PreCommand", at("exit")).message).toContain("the plugin @x/p's handler guard crashed");
    expect(hookBlockedError("PreMerge", at("invalid")).message).toContain("the plugin @x/p's handler guard gave a bad reply");
    expect(hookBlockedError("PreMerge", at("tooLarge")).message).toContain("the plugin @x/p's handler guard gave a reply over 64 KiB");
    expect(hookBlockedError("UserPrompt", at("unavailable")).details).toMatchObject({ failure: "unavailable", plugin: "@x/p", handler: "guard" });
    expect(hookBlockedError("UserPrompt", at("unavailable")).details).not.toHaveProperty("timeoutS");
  });

  test("plugin_on_timeout_allow_opts_out: an advisory handler's failure passes with its notice", async () => {
    const f = fixture();
    const config = pluginConfig(f, [{ event: "PreCommand", handler: "lint", onTimeout: "allow" }, { event: "UserPrompt", handler: "lint", onTimeout: "allow" }]);
    const e = engine(f, { config, plugins: { run: async () => ({ kind: "exit", detail: "PLUGIN_CRASHED" }), digest: () => "d" } });
    expect((await fire(e, "PreCommand")).blocked).toBeUndefined();
    expect((await fire(e, "UserPrompt")).blocked).toBeUndefined();
    expect(f.notices.map((n) => n.notice)).toEqual([
      { hook: { event: "PreCommand", id: "plugin:@x/p/lint", layer: "plugin", failed: "exit", detail: "PLUGIN_CRASHED" } },
      { hook: { event: "UserPrompt", id: "plugin:@x/p/lint", layer: "plugin", failed: "exit", detail: "PLUGIN_CRASHED" } },
    ]);
    // Listed with it, as a command hook's `onTimeout` is.
    expect(config.list(undefined).hooks.filter((h) => h.layer === "plugin").map((h) => h.onTimeout)).toEqual(["allow", "allow"]);
  });

  test("plugin_on_timeout_allow_cannot_loosen_pre_merge_or_pre_render: they fail closed (first-class spec §14 item 16)", async () => {
    const f = fixture();
    const config = pluginConfig(f, [{ event: "PreMerge", handler: "gate", onTimeout: "allow" }, { event: "PreRender", handler: "gate", onTimeout: "allow" }]);
    const e = engine(f, { config, plugins: { run: async () => ({ kind: "exit", detail: "PLUGIN_CRASHED" }), digest: () => "d" } });
    for (const event of ["PreMerge", "PreRender"] as const) {
      expect((await fire(e, event)).blocked, event).toEqual({ hook: "plugin:@x/p/gate", reason: "failed", layer: "plugin", failure: { kind: "exit", plugin: { id: "@x/p", handler: "gate" } } });
      // Its fix does not offer `onTimeout: allow`, which cannot lift it here.
      const err = hookBlockedError(event, { hook: "plugin:@x/p/gate", reason: "failed", layer: "plugin", failure: { kind: "exit", plugin: { id: "@x/p", handler: "gate" } } });
      expect(err.fix).toBe("fix or update the plugin @x/p, or disable it (finisherd plugin disable @x/p)");
    }
  });

  test("pre_render_fails_closed_for_every_layer: HOOK_BLOCKED {hook, reason, event, layer} with the fix", { timeout: 30_000 }, async () => {
    const f = fixture();
    const failing = [hook("render-check", "PreRender", ["--exit", "3"])];
    const write: Record<Exclude<HookLayer, "plugin">, () => void> = { managed: () => managed(f, failing), user: () => user(f, failing), project: () => project(f, failing), local: () => local(f, failing) };
    for (const [layer, put] of Object.entries(write)) {
      managed(f, []);
      user(f, []);
      local(f, []);
      f.trusts.delete("p1");
      project(f, [], false);
      put();
      const out = await fire(engine(f), "PreRender");
      expect(out.blocked, layer).toEqual({ hook: "render-check", reason: "failed", layer, failure: { kind: "exit" } });
      const err = hookBlockedError("PreRender", out.blocked!);
      expect(err).toMatchObject({ code: "HOOK_BLOCKED", details: { hook: "render-check", reason: "failed", event: "PreRender", layer, failure: "exit" } });
      expect(err.message).toBe(`the PreRender hook render-check (${layer}) blocked this: it exited with an error, and it fails closed`);
      expect(err.fix).toBe(`fix or disable hook \`render-check\` (\`${layer}\`), or set its \`onTimeout: allow\` to export without it`);
    }
    // The plugin layer too, named as a handler.
    managed(f, []);
    user(f, []);
    local(f, []);
    const e = engine(f, { config: pluginConfig(f, [{ event: "PreRender", handler: "check" }]), plugins: { run: async () => ({ kind: "exit", detail: "PLUGIN_CRASHED" }), digest: () => "d" } });
    expect((await fire(e, "PreRender")).blocked).toMatchObject({ hook: "plugin:@x/p/check", reason: "failed", layer: "plugin" });
    // A timeout, with its seconds.
    user(f, [hook("slow-render", "PreRender", ["--sleep", "5000"], { timeoutS: 1 })]);
    const slow = await fire(engine(f), "PreRender");
    expect(slow.blocked).toEqual({ hook: "slow-render", reason: "timeout", layer: "user", failure: { kind: "timeout", timeoutS: 1 } });
    expect(hookBlockedError("PreRender", slow.blocked!).message).toBe("the PreRender hook slow-render (user) blocked this: it did not answer within 1 s, and it fails closed");
    // `onTimeout: allow` exports without it; a user hook on another event keeps 7F's `allow`.
    user(f, [hook("render-check", "PreRender", ["--exit", "3"], { onTimeout: "allow" }), hook("cmd", "PreCommand", ["--exit", "3"])]);
    const loose = engine(f);
    expect((await fire(loose, "PreRender")).blocked).toBeUndefined();
    expect((await fire(loose, "PreCommand")).blocked).toBeUndefined();
  });

  test("a PreMerge failure block says why and how to merge without it", () => {
    const err = hookBlockedError("PreMerge", { hook: "gate", reason: "failed", layer: "local", failure: { kind: "signal" } });
    expect(err.message).toBe("the PreMerge hook gate (local) blocked this: it was killed by a signal, and it fails closed");
    expect(err.fix).toBe("fix or disable hook `gate` (`local`), or set its `onTimeout: allow` to merge without it");
  });

  test("hook_not_run_stays_a_silent_skip_on_every_event: changed and notReceived", async () => {
    const f = fixture();
    let answer: HookRun = { notRun: "notReceived", detail: "hooks:observe for the event is not granted" };
    const e = engine(f, { config: pluginConfig(f, EVENTS.map((event) => ({ event, handler: "h" }))), plugins: { run: async () => answer, digest: () => "d" } });
    for (const r of [answer, { notRun: "changed", detail: "the hooks file changed" } as HookRun]) {
      answer = r;
      for (const event of EVENTS) expect(await fire(e, event), event).toEqual({ ran: 0 });
    }
    expect(f.notices).toEqual([]);
    expect(f.audits).toEqual([]);
  });
});

describe("server.status (Decision 21)", () => {
  test("server_status_reports_counters", { timeout: 60_000 }, async () => {
    const serverData = join(tmp, "server");
    mkdirSync(serverData, { recursive: true });
    copyFileSync(FAKE, join(serverData, "fake-hook.mjs"));
    // An agent's hook only: with `principals: all` it would also block the person's own
    // `server.status` below (a call of no project fires the server layers, Task 7 review).
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ hooks: [hook("guard", "PreCommand", block("no"))] }));
    const server = new AgentServer(serverData, { hooks: { status: DIRECT } });
    await server.start();
    try {
      const agent = { kind: "agent" as const, id: "01JAGENTAGENTAGENTAGENTAGE", scopes: [], projects: "*" as const, branches: "*" as const, human: false };
      const out = await Effect.runPromise(server.agents.hookWiring.engine.fire("PreCommand", { projectId: "p0", principal: agent }, {}));
      // No such project: its hooks fail (Decision 3) and fail open.
      expect(out.blocked).toBeUndefined();
      // The wire's names (#571): `hookStats`, per event `byEvent`, counts `<name>Total`.
      const status = ok<{ hookStats: { byEvent: Record<string, unknown>; droppedTotal: number; unreadable: string[] } }>(await (await server.local()).call("server.status", {}));
      expect(status.hookStats.byEvent.PreCommand).toEqual({ runsTotal: 0, blocksTotal: 0, timeoutsTotal: 0, failuresTotal: 1 });
      expect(status.hookStats.droppedTotal).toBe(0);
      expect(status.hookStats.unreadable).toEqual([]);
      expect(readFileSync(join(serverData, "settings.json"), "utf8")).toContain("guard");
    } finally {
      await server.stop();
    }
  });
});
