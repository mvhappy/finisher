// Codex usage, cost and budgets (plan 7E Task 13; Decisions 11, 15; Review Focus 4; the auto-modes
// plan §3.4): the adapter's usage memory (`codex/usage.ts`) on its own, then the adapter over a
// counting budget gate, then the real runtime, store and `control.db` over `fake-codex` (direct
// mode). Codex reports tokens only: `thread/tokenUsage/updated.total` is cumulative per thread and
// carried over a resume (the fake keeps it with the thread, as the rollout does).
import { existsSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Node, ProviderEvent, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { CallGate, ProjectedUsage } from "../src/agent/adapter.ts";
import { CodexUsage, codexOffset, serviceTierRefusal, ZERO_CODEX } from "../src/agent/codex/usage.ts";
import { invalidateCodexDetection } from "../src/agent/codex/detect.ts";
import { lastBaseline } from "../src/agent/provider-pid.ts";
import { setSandboxStatusSource } from "../src/sandbox/status.ts";
import { type Ctx, codexServer as serverFor, errors, MODEL, nodesOf, openWatched, type Running, sent, sessions, settle, until, waitFor } from "./support/codex-session.ts";
import { FAKE_CODEX } from "./support/fake-codex.ts";
import { ok } from "./support/ndjson-client.ts";

const WIN = process.platform === "win32";
const REQUIRE = process.env.FIN_REQUIRE_SERVER === "1";
const withFake = test.skipIf(WIN || (!existsSync(FAKE_CODEX) && !REQUIRE));

// ---- the usage memory on its own ----

type B = { i?: number; c?: number; o?: number; r?: number; w?: number };
/** A `TokenUsageBreakdown` as Codex reports it: `inputTokens` includes the cached part. */
const bd = (b: B) => ({ inputTokens: b.i ?? 0, cachedInputTokens: b.c ?? 0, outputTokens: b.o ?? 0, reasoningOutputTokens: b.r ?? 0, totalTokens: (b.i ?? 0) + (b.o ?? 0), ...(b.w === undefined ? {} : { cacheWriteInputTokens: b.w }) });
const upd = (total: B, last: B = total) => ({ threadId: "t", turnId: "u", tokenUsage: { total: bd(total), last: bd(last) } });
const tok = (e: ProviderEvent[]) => e.filter((x) => x.type === "usage").map((x) => (x.type === "usage" ? { input: x.input, output: x.output, cacheRead: x.cacheRead, cacheWrite: x.cacheWrite, reasoning: x.reasoning } : null));
const NONE = () => ({});

describe("usage memory", () => {
  test("usage_delta_of_total: each update is the delta of total over the last total seen, never of last", () => {
    const u = new CodexUsage({ cost: NONE });
    // `last` is deliberately wrong: the charge follows `total` alone.
    expect(tok(u.usage(upd({ i: 1200, c: 400, o: 80, r: 16 }, { i: 1 })))).toEqual([{ input: 800, output: 80, cacheRead: 400, cacheWrite: 0, reasoning: 16 }]);
    expect(tok(u.usage(upd({ i: 1500, c: 600, o: 100, r: 20, w: 7 }, { i: 9999, o: 9999 })))).toEqual([{ input: 100, output: 20, cacheRead: 200, cacheWrite: 7, reasoning: 4 }]);
    // Nothing new is no event; reasoning is part of output, never above it.
    expect(u.usage(upd({ i: 1500, c: 600, o: 100, r: 20, w: 7 }))).toEqual([]);
    expect(tok(u.usage(upd({ i: 1500, c: 600, o: 101, r: 90, w: 7 })))).toEqual([{ input: 0, output: 1, cacheRead: 0, cacheWrite: 0, reasoning: 1 }]);
    expect(u.totals()).toEqual({ input: 900, output: 101, cacheRead: 600, cacheWrite: 7, reasoning: 90, costMicros: 0 });
  });

  test("a total below the last one seen counts on from it; an instance's first update is charged at least its own last", () => {
    // A resumed thread whose restored total is short of what was seen (a kill lost the last update).
    const u = new CodexUsage({ offset: { ...ZERO_CODEX, input: 500, output: 50 }, cost: NONE });
    expect(tok(u.usage(upd({ i: 300, o: 20 }, { i: 30, o: 4 })))).toEqual([{ input: 30, output: 4, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
    expect(tok(u.usage(upd({ i: 310, o: 25 }, { i: 10, o: 5 })))).toEqual([{ input: 10, output: 5, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
    // Later updates follow `total` alone: a repeated one is nothing.
    expect(u.usage(upd({ i: 310, o: 25 }, { i: 10, o: 5 }))).toEqual([]);
    // A total that falls mid-instance (a revert's reload) is still charged its response (review finding 1).
    expect(tok(u.usage(upd({ i: 200, o: 26 }, { i: 7, o: 1 })))).toEqual([{ input: 7, output: 1, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
    expect(tok(u.usage(upd({ i: 205, o: 27 }, { i: 9, o: 9 })))).toEqual([{ input: 5, output: 1, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
  });

  test("resume_first_total_fail_closed: no baseline charges the restored total in full; a clean one pins it", () => {
    const resumedFirst = upd({ i: 1100, o: 110 }, { i: 100, o: 10 });
    // No baseline (a process that never reported, or none recorded): the whole restored total.
    expect(tok(new CodexUsage({ offset: codexOffset(undefined, ZERO_CODEX), cost: NONE }).usage(resumedFirst))).toEqual([{ input: 1100, output: 110, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
    // The last process saw 1000/100 and the ledger charged all of it: only the new turn.
    const seen = { ...ZERO_CODEX, input: 1000, output: 100 };
    const b = { cli: seen, offset: ZERO_CODEX, charged: ZERO_CODEX };
    expect(tok(new CodexUsage({ offset: codexOffset(b, seen), cost: NONE }).usage(resumedFirst))).toEqual([{ input: 100, output: 10, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
  });

  test("the baseline is never trusted beyond what the ledger charged (mutant: baseline always trusted)", () => {
    // The process saw 1000 input, but only 400 of it reached the ledger: the rest is charged again.
    const b = { cli: { ...ZERO_CODEX, input: 1000, reasoning: 30 }, offset: ZERO_CODEX, charged: ZERO_CODEX };
    expect(codexOffset(b, { ...ZERO_CODEX, input: 400, reasoning: 30 })).toEqual({ ...ZERO_CODEX, input: 400, reasoning: 30 });
    // An earlier offset counts: a process that counted from 200 and charged 300 since pins 500.
    const b2 = { cli: { ...ZERO_CODEX, input: 900 }, offset: { ...ZERO_CODEX, input: 200 }, charged: { ...ZERO_CODEX, input: 1000 } };
    expect(codexOffset(b2, { ...ZERO_CODEX, input: 1300 }).input).toBe(500);
    // A 7D record (no `reasoning`) reads as none.
    const old = { cli: { input: 9, output: 0, cacheRead: 0, cacheWrite: 0, costMicros: 0 }, offset: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, costMicros: 0 }, charged: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, costMicros: 0 } };
    expect(codexOffset(old, { ...ZERO_CODEX, input: 9, reasoning: 5 }).reasoning).toBe(0);
  });

  test("the baseline is noted at each changed total only", () => {
    const noted: unknown[] = [];
    const u = new CodexUsage({ cost: NONE, onTotal: (t) => noted.push(t) });
    u.usage(upd({ i: 10, o: 1 }));
    u.usage(upd({ i: 10, o: 1 }));
    u.usage(upd({ i: 12, o: 1 }));
    expect(noted).toEqual([{ ...ZERO_CODEX, input: 10, output: 1 }, { ...ZERO_CODEX, input: 12, output: 1 }]);
  });

  test("money per account: the cost function's basis on each event (Decision 11)", () => {
    const seen: unknown[] = [];
    const u = new CodexUsage({ cost: (t) => (seen.push(t), { costBasis: "subscription", costMicros: t.output * 10 }) });
    expect(u.usage(upd({ i: 100, c: 20, o: 5 }))).toEqual([{ type: "usage", input: 80, output: 5, cacheRead: 20, cacheWrite: 0, reasoning: 0, costMicros: 50, costBasis: "subscription" }]);
    expect(seen).toEqual([{ input: 80, output: 5, cacheRead: 20, cacheWrite: 0, reasoning: 0 }]);
    // An API key: no basis, no money (the runtime prices the tokens).
    expect(new CodexUsage({ cost: NONE }).usage(upd({ i: 3, o: 1 }))).toEqual([{ type: "usage", input: 3, output: 1, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
  });

  test("an API-key instance on a non-default service tier is refused PRICING_UNKNOWN; a plan passes whatever the tier", () => {
    const facts = (tier: string | null) => ({ thread: { serviceTier: tier }, config: null }) as unknown as Parameters<typeof serviceTierRefusal>[1];
    expect(serviceTierRefusal("apiKey", facts(null), MODEL)).toBeNull();
    expect(serviceTierRefusal("apiKey", facts("default"), MODEL)).toBeNull();
    expect(serviceTierRefusal("apiKey", facts("flex"), MODEL)).toMatchObject({ code: "PRICING_UNKNOWN", details: { provider: "openai", model: MODEL, harness: "codex", reason: "serviceTier", tier: "flex" } });
    expect(serviceTierRefusal("apiKey", facts("auto"), MODEL)).toMatchObject({ code: "PRICING_UNKNOWN" });
    expect(serviceTierRefusal("chatgpt", facts("priority"), MODEL)).toBeNull();
  });
});

// ---- over fake-codex ----

const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY, bin: process.env.FIN_CODEX_BIN };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready], ["FIN_CODEX_BIN", saved.bin]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});
const ctx: Ctx = { tmp: "", server: undefined, restore: undefined, cleanups: [] };
beforeEach(() => {
  ctx.tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-codex-budget-")));
});
afterEach(async () => {
  for (const c of ctx.cleanups.splice(0).reverse()) await c();
  await ctx.server?.stop();
  ctx.server = undefined;
  if (ctx.restore !== undefined) setSandboxStatusSource(ctx.restore);
  ctx.restore = undefined;
  invalidateCodexDetection();
  if (saved.bin === undefined) delete process.env.FIN_CODEX_BIN;
  else process.env.FIN_CODEX_BIN = saved.bin;
  rmSync(ctx.tmp, { recursive: true, force: true });
});

const usageStep = (last: Record<string, number>) => ({ usage: { last } });
const nodes = (id: string): Node[] => nodesOf(ctx, id);
const usages = (id: string) => nodes(id).filter((n) => n.kind === "usage").map((n) => n.payload as Record<string, unknown>);
const ledger = (id: string, kind: "tokens" | "money") => ctx.server!.core.store.ledger().read(id, kind);
const get = (id: string): Session => ctx.server!.core.store.get(id)!;
async function begin(r: Running, budget?: Record<string, number>): Promise<Session> {
  return ok<{ sessionInfo: Session }>(await r.local.call("agent.session.start", { projectId: r.projectId, harness: "codex", model: MODEL, prompt: "go", ...(budget === undefined ? {} : { budget }) })).sessionInfo;
}
/** The model's price, as the owner sets it (`agents.models`, OpenRouter's `openai/<id>`): $2/M in, $8/M out, $0.5/M cached. */
const PRICED = { models: [{ id: `openai/${MODEL}`, provider: "openrouter", window: 200_000, price: { input: 2_000_000, output: 8_000_000, cacheRead: 500_000, cacheWrite: 0 } }] };
const apiKey = () => writeFileSync(join(ctx.tmp, "home", ".codex", "fake-account.json"), JSON.stringify({ type: "apiKey" }));

describe("the gate (Decision 15)", () => {
  function counting() {
    const calls: ProjectedUsage[] = [];
    let released = 0;
    const gate: CallGate = { beforeCall: (p) => (calls.push(p), { ok: true }), release: () => void released++ };
    return { gate, calls, released: () => released };
  }

  withFake("gate_once_per_turn: one check per Codex turn whatever its updates; a turn with none returns its reservation", async () => {
    const g = counting();
    const turns = [{ steps: [usageStep({ inputTokens: 5, outputTokens: 1 }), usageStep({ inputTokens: 7, outputTokens: 2 }), { say: "ok" }] }, { steps: [{ say: "nothing used" }] }];
    const w2 = await openWatched(ctx, { turns }, { deps: { remaining: () => ({ tokens: 300, moneyMicros: null }) }, gate: g.gate });
    await Effect.runPromise(w2.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w2, (e) => e.type === "turnCompleted");
    expect(g.calls).toEqual([{ input: 0, output: 300, cacheRead: 0, cacheWrite: 0, reasoning: 0 }]);
    expect(w2.events.filter((e) => e.type === "usage")).toHaveLength(2);
    expect(g.released()).toBe(0);
    await Effect.runPromise(w2.provider.startTurn({ runId: "r2", text: "again" }));
    await until(() => (w2.events.filter((e) => e.type === "turnCompleted").length === 2 ? true : undefined));
    expect(g.calls).toHaveLength(2);
    expect(g.released()).toBe(1);
  });

  withFake("turnStarted names each Codex turn once (Decision 18), after the id-less one the contract starts with", async () => {
    const w = await openWatched(ctx, { turns: [{ steps: [{ say: "one" }] }] });
    await Effect.runPromise(w.provider.startTurn({ runId: "r1", text: "go" }));
    await waitFor(w, (e) => e.type === "turnCompleted");
    const started = w.events.filter((e) => e.type === "turnStarted");
    expect(started).toHaveLength(2);
    expect(started[0]).toEqual({ type: "turnStarted" });
    expect(started[1]).toMatchObject({ type: "turnStarted", providerTurnId: expect.stringMatching(/^[0-9a-f-]{36}$/) });
  });
});

describe("through the runtime", () => {
  withFake("live_tokens_stop_mid_turn: an update past the limit interrupts the turn, BUDGET_EXCEEDED, a budget card", async () => {
    const r = await serverFor(ctx, { turns: [{ steps: [usageStep({ inputTokens: 1500, outputTokens: 10 }), { expect: "interrupt" }] }] });
    const s = await begin(r, { tokens: 1000 });
    const t0 = Date.now();
    const done = await settle(r, s.id);
    expect(Date.now() - t0).toBeLessThan(15_000);
    expect(done).toMatchObject({ status: "interrupted", statusReason: "BUDGET_EXCEEDED" });
    expect(errors(nodes(s.id))).toEqual([expect.objectContaining({ code: "BUDGET_EXCEEDED" })]);
    await until(() => (ctx.server!.core.store.approvals(s.id).length > 0 ? true : undefined));
    expect(ctx.server!.core.store.approvals(s.id)).toMatchObject([{ kind: "budget", status: "open", subject: { kind: "tokens", limit: 1000 } }]);
    expect(sent(sessions(r.fake.observed)[0], "turn/interrupt")).toHaveLength(1);
    expect(ledger(s.id, "tokens")).toMatchObject({ used: 1510, reserved: 0 });
  });

  withFake("tail_charged_to_last_run: an update after its turn ended is the run's", async () => {
    // Codex's turn/completed first, then an update for it (the run already closed): the tail.
    const ended = { method: "turn/completed", params: { threadId: "$threadId", turn: { id: "$turnId", rootTurnId: "$turnId", items: [], itemsView: "notLoaded", status: "completed", error: null, startedAt: null, completedAt: 1, durationMs: 1 } } };
    const r = await serverFor(ctx, { turns: [{ steps: [{ say: "done" }, { emit: [ended] }, { sleep: 300 }, usageStep({ inputTokens: 40, outputTokens: 4 })] }] });
    const s = await begin(r);
    await settle(r, s.id);
    await until(() => (usages(s.id).length === 1 ? true : undefined));
    const runId = ctx.server!.core.store.runs(s.id)[0]!.id;
    expect(nodes(s.id).find((n) => n.kind === "usage")!.runId).toBe(runId);
    expect(get(s.id).usage).toMatchObject({ input: 40, output: 4 });
    expect(ledger(s.id, "tokens").used).toBe(44);
  });

  withFake("subscription_tokens_charged_money_shown: a plan's tokens are charged, its money shown, never charged", async () => {
    const r = await serverFor(ctx, { turns: [{ steps: [usageStep({ inputTokens: 1000, cachedInputTokens: 200, outputTokens: 100 })] }] }, { agents: PRICED });
    const s = await begin(r, { moneyMicros: 1_000_000, tokens: 100_000 });
    expect((await settle(r, s.id)).status).toBe("idle");
    // 800 input at $2/M, 100 output at $8/M, 200 cached at $0.5/M: 1600 + 800 + 100 micros.
    expect(usages(s.id)).toEqual([expect.objectContaining({ input: 800, output: 100, cacheRead: 200, moneyMicros: 2500, costBasis: "subscription" })]);
    expect(get(s.id).usage).toMatchObject({ moneyMicros: 2500, costBasis: "subscription" });
    expect(ledger(s.id, "money").used).toBe(0);
    expect(ledger(s.id, "tokens").used).toBeGreaterThan(0);
  });

  withFake("a plan account with no listed price: subscription, no money (Q7 ruling)", async () => {
    const r = await serverFor(ctx, { turns: [{ steps: [usageStep({ inputTokens: 10, outputTokens: 1 })] }] });
    const s = await begin(r, { moneyMicros: 1_000_000 });
    expect((await settle(r, s.id)).status).toBe("idle");
    expect(usages(s.id)).toEqual([expect.objectContaining({ input: 10, output: 1, moneyMicros: 0, costBasis: "subscription" })]);
    expect(ledger(s.id, "money").used).toBe(0);
  });

  withFake("chargePlanMoney: the plan's money is charged as reported", async () => {
    const r = await serverFor(ctx, { turns: [{ steps: [usageStep({ inputTokens: 1000, outputTokens: 100 })] }] }, { agents: PRICED, codex: { chargePlanMoney: true } });
    const s = await begin(r, { moneyMicros: 1_000_000 });
    expect((await settle(r, s.id)).status).toBe("idle");
    expect(usages(s.id)).toEqual([expect.objectContaining({ moneyMicros: 2800, costBasis: "reported" })]);
    expect(ledger(s.id, "money").used).toBe(2800);
  });

  withFake("priced_money_charged: an API key's tokens are priced from the listing and charged", async () => {
    const r = await serverFor(ctx, { turns: [{ steps: [usageStep({ inputTokens: 1000, outputTokens: 100 })] }] }, { agents: PRICED });
    apiKey();
    invalidateCodexDetection();
    const s = await begin(r, { moneyMicros: 1_000_000 });
    expect((await settle(r, s.id)).status).toBe("idle");
    expect(usages(s.id)).toEqual([expect.objectContaining({ input: 1000, output: 100, moneyMicros: 2800, costBasis: "priced" })]);
    expect(ledger(s.id, "money").used).toBe(2800);
  });

  withFake("an API key on a non-default service tier is refused PRICING_UNKNOWN before any turn", async () => {
    const r = await serverFor(ctx, { turns: [{ steps: [usageStep({ inputTokens: 1, outputTokens: 1 })] }] }, { agents: PRICED });
    apiKey();
    writeFileSync(join(ctx.tmp, "home", ".codex", "config.toml"), 'service_tier = "flex"\n');
    invalidateCodexDetection();
    // The start opens the first process: its check refuses it, so no session and no turn.
    const e = await r.local.call("agent.session.start", { projectId: r.projectId, harness: "codex", model: MODEL, prompt: "go" });
    expect(e.ok ? undefined : e.error).toMatchObject({ code: "PRICING_UNKNOWN", details: { provider: "openai", model: MODEL, reason: "serviceTier", tier: "flex" } });
    expect(sessions(r.fake.observed).flatMap((p) => sent(p, "turn/start"))).toEqual([]);
  });

  withFake("guardian_usage_charged_if_reported (R4): only what the parent thread's updates report", async () => {
    // TODO(7E Task 0): whether 0.167.0 counts the guardian's sub-thread in them. Pinned: a reviewed
    // command costs only the parent's reported tokens.
    const r = await serverFor(ctx, { turns: [{ steps: [{ command: { command: "touch x", needs: "outsideWrite", guardian: "approved" } }, usageStep({ inputTokens: 12, outputTokens: 3 })] }] });
    const s = await begin(r);
    expect((await settle(r, s.id)).status).toBe("idle");
    expect(nodes(s.id).some((n) => n.kind === "approval" && (n.payload as { reviewer?: string }).reviewer === "guardian")).toBe(true);
    expect(usages(s.id)).toEqual([expect.objectContaining({ input: 12, output: 3 })]);
    expect(ledger(s.id, "tokens").used).toBe(15);
  });

  for (const ended of ["clean", "killed"] as const) {
    withFake(`resume_first_total_fail_closed through the runtime (${ended}): the resumed thread's restored total is not charged again`, async () => {
      const first = { steps: [usageStep({ inputTokens: 1000, outputTokens: 100 }), ...(ended === "killed" ? [{ crash: { signal: "KILL" } }] : [])] };
      const r = await serverFor(ctx, { turns: [first, { steps: [usageStep({ inputTokens: 100, outputTokens: 10 })] }] }, { codex: { idleCloseS: 1 } });
      const s = await begin(r);
      const after = await settle(r, s.id);
      if (ended === "killed") {
        expect(after.status).toBe("interrupted");
        ok(await r.local.call("agent.session.resume", { sessionId: s.id }));
      } else {
        // The idle close ends the process cleanly (stdin's end); its baseline is the last total.
        await until(() => (sessions(r.fake.observed)[0]?.exit !== undefined ? true : undefined));
        await new Promise((res) => setTimeout(res, 300));
      }
      expect(lastBaseline(join(r.serverData, "agents", s.id))?.cli).toMatchObject({ input: 1000, output: 100 });
      ok(await r.local.call("agent.session.prompt", { sessionId: s.id, text: "again" }));
      await until(() => (usages(s.id).length === 2 ? true : undefined));
      const done = await settle(r, s.id);
      expect(done.status).toBe("idle");
      expect(usages(s.id).map((u) => [u.input, u.output])).toEqual([[1000, 100], [100, 10]]);
      expect(ledger(s.id, "tokens").used).toBe(1210);
    });
  }
});

