// A budget card stays the way back while it is open (owner decision 2026-11-14; the 7D Task 16
// re-check's recovery gap): a resume or a prompt of a session stopped by its budget, with the
// card open and the budget still used up, is refused `BUDGET_EXCEEDED` naming that card, which
// is shown again to the watchers; the card is never expired by it, no second card is opened,
// nothing runs, and approving the card raises the budget and lets the session run on. Over the
// fake provider (`fake.ts`) and the real store, as `agent-runtime.test.ts`.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Approval, FinError, WatchItem } from "@finisher/contracts";
import { Effect, Fiber, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { DEFAULT_BUDGET } from "../src/agent/budget.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { FakeAdapter, type FakeScript } from "../src/agent/fake.ts";
import { utcDay } from "../src/agent/ledger.ts";
import { AgentStore } from "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { makeRuntime, META, PEOPLE } from "./support/runtime-doubles.ts";

let dir: string;
let control: ControlStore;
let clock: ReturnType<typeof manualClock>;
let store: AgentStore;
const cleanups: (() => Promise<void>)[] = [];

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-budget-card-"));
  clock = manualClock(Date.now());
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, dir, clock, systemIds(clock));
});

afterEach(async () => {
  for (const c of cleanups.splice(0)) await c();
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const failure = async (e: Effect.Effect<unknown, FinError>) => Effect.runPromise(Effect.flip(e));

async function until(f: () => boolean, what = "condition", ms = 5000): Promise<void> {
  const t0 = Date.now();
  while (!f()) {
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 5));
  }
}

/** One turn of 5000 tokens: over a 1000-token budget, so the session stops after it. */
const spend: FakeScript = {
  name: "spend",
  turns: [[{ emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "spent" }] }, { type: "usage", input: 5000, output: 10, cacheRead: 0, cacheWrite: 0, reasoning: 0 }] }]],
};
/** A short turn within a raised budget. */
const finish: FakeScript = {
  name: "finish",
  turns: [[{ emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "finished" }] }, { type: "usage", input: 50, output: 5, cacheRead: 0, cacheWrite: 0, reasoning: 0 }] }]],
};

function harness(scripts: FakeScript[], opts: Parameters<typeof makeRuntime>[2] = {}) {
  const adapter = FakeAdapter(scripts);
  // The hooks' tap (7F Decision 18): what `RuntimeEngine.publish` hands it.
  const tapped: WatchItem[] = [];
  const sessionEvents = { published: (_: string, i: WatchItem) => void tapped.push(i), budget: () => {} };
  const h = makeRuntime({ store, control }, adapter, { clock, sessionEvents, ...opts });
  cleanups.push(() => h.runtime.close());
  return { ...h, fake: adapter.log, tapped: (id: string) => tapped.filter((i) => i.type === "approvalOpened" && i.approval.id === id).length };
}

type H = ReturnType<typeof harness>;

/** A watch of the session, once subscribed: its snapshot's status has arrived. */
async function watch(h: H, sessionId: string) {
  const items: WatchItem[] = [];
  const fiber = Effect.runFork(Stream.runForEach(h.runtime.watch(sessionId), (i) => Effect.sync(() => void items.push(i))));
  cleanups.push(() => Effect.runPromise(Fiber.interrupt(fiber)));
  await until(() => items.some((i) => i.type === "statusChanged"), "the watch's snapshot");
  return { items, shown: (id: string) => items.filter((i) => i.type === "approvalOpened" && i.approval.id === id).length };
}

const status = (id: string) => store.get(id)!.status;
const DAY_MS = 86_400_000;
const toolTurn = (id: string, argv: string[]) => [{ emit: [{ type: "toolStarted", providerId: id, tool: "fin", input: { argv } }] }, { awaitTool: id }];
const budgetCards = (id: string) => store.approvals(id).filter((a) => a.kind === "budget");

/** A session stopped by its 1000-token budget, with its one open budget card. */
async function stopped(h: H): Promise<{ id: string; card: Approval }> {
  await h.runtime.boot();
  const { session } = await run(h.runtime.start({ projectId: "P1", prompt: "go", budget: { tokens: 1000 } }, PEOPLE, META));
  await until(() => status(session.id) === "interrupted" && budgetCards(session.id).length === 1, "the budget stop");
  expect(store.get(session.id)!.statusReason).toBe("BUDGET_EXCEEDED");
  const [card] = budgetCards(session.id);
  expect(card).toMatchObject({ status: "open", subject: { kind: "tokens", used: 5010, limit: 1000 } });
  return { id: session.id, card: card! };
}

/** The refusal of a session whose budget card `card` is open: it names the card, and the card's own reading. */
function namesCard(e: FinError, card: Approval): void {
  expect(e).toMatchObject({ code: "BUDGET_EXCEEDED", details: { approval: card.id, ...(card.subject as object) } });
  expect(e.fix).toContain(card.id);
}

/** The card is the session's only one, still open, and the session still waits on it. */
function stillOpen(id: string, card: Approval): void {
  expect(budgetCards(id).map((a) => [a.id, a.status])).toEqual([[card.id, "open"]]);
  expect(store.approvals(id)).toHaveLength(1);
  expect(status(id)).toBe("interrupted");
  expect(store.get(id)!.statusReason).toBe("BUDGET_EXCEEDED");
}

/** A session stopped by the server's 1000-µUSD day (its own tokens limit `tokens`), with its one open card. */
async function dailyStopped(h: H, tokens = 1_000_000): Promise<{ id: string; card: Approval }> {
  await h.runtime.boot();
  const { session } = await run(h.runtime.start({ projectId: "P1", prompt: "go", budget: { tokens } }, PEOPLE, META));
  await until(() => status(session.id) === "interrupted" && budgetCards(session.id).length === 1, "the daily cap's stop");
  const [card] = budgetCards(session.id);
  expect(card!.subject).toEqual({ kind: "dailyMoney", used: 2000, limit: 1000 });
  return { id: session.id, card: card! };
}
const costly: FakeScript = { name: "costly", turns: [[{ emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "dear" }] }, { type: "usage", input: 10, output: 10, cacheRead: 0, cacheWrite: 0, reasoning: 0, costMicros: 2000 }] }]] };
const daily = { defaults: { ...DEFAULT_BUDGET, dailyMoneyMicros: 1000 } };

describe("an open budget card is re-surfaced, never expired, by a resume or a prompt", () => {
  test("budget_card_resume_names_the_open_card", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const w = await watch(h, id);
    const shownBefore = w.shown(card.id);

    namesCard(await failure(h.runtime.resume(id, PEOPLE)), card);
    stillOpen(id, card);
    // Shown again to the watchers: the same card (same id, same row), not a new one.
    await until(() => w.shown(card.id) === shownBefore + 1, "the card re-published");
    const again = w.items.filter((i) => i.type === "approvalOpened").at(-1)!;
    expect(again).toMatchObject({ type: "approvalOpened", approval: { id: card.id, kind: "budget", status: "open" } });
    // The hooks' `Approval` fired once, at the open; showing the card again does not fire it again.
    expect(h.tapped(card.id)).toBe(1);
    // A resume with a prompt is refused the same way, before its prompt runs.
    namesCard(await failure(h.runtime.resume(id, PEOPLE, "go on")), card);
    stillOpen(id, card);
    expect(store.runs(id)).toHaveLength(1);
  });

  test("budget_card_prompt_after_a_refused_resume_names_the_card", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const w = await watch(h, id);
    namesCard(await failure(h.runtime.resume(id, PEOPLE)), card);
    await until(() => w.shown(card.id) >= 1, "the card shown by the resume");
    const shown = w.shown(card.id);

    namesCard(await failure(h.runtime.prompt(id, "more", PEOPLE)), card);
    stillOpen(id, card);
    await until(() => w.shown(card.id) === shown + 1, "the card shown by the prompt");
    // A steer of the stopped session would start a run: refused the same way.
    namesCard(await failure(h.runtime.steer(id, "more", PEOPLE)), card);
    stillOpen(id, card);
    expect(store.runs(id)).toHaveLength(1);
  });

  test("budget_card_approved_resumes_and_the_run_completes", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    namesCard(await failure(h.runtime.resume(id, PEOPLE)), card);
    namesCard(await failure(h.runtime.prompt(id, "more", PEOPLE)), card);

    const answered = await run(h.runtime.approve(card.id, "allow", { tokens: 100_000 }, PEOPLE));
    expect(answered.session.status).toBe("idle");
    expect(answered.approval).toMatchObject({ id: card.id, status: "answered", decision: "allow", consumedAt: expect.any(Number) });
    expect(store.ledger().read(id, "tokens").limit).toBe(101_000);
    const next = await run(h.runtime.prompt(id, "go on within the new budget", PEOPLE));
    await until(() => status(id) === "idle" && store.run(next.id)!.status !== "running", "the run's end");
    expect(store.run(next.id)).toMatchObject({ status: "completed" });
    expect(h.fake.turns.map((t) => t.text)).toEqual(["go", "go on within the new budget"]);
    // Still the one card, answered: no other was ever opened.
    expect(store.approvals(id).map((a) => a.id)).toEqual([card.id]);
  });

  test("budget_card_survives_a_restart_and_is_named_by_the_next_resume", async () => {
    const first = harness([spend]);
    const { id, card } = await stopped(first);
    await first.runtime.abandon();

    // The restart: a new store and runtime over the same control.db.
    store = new AgentStore(control, dir, clock, systemIds(clock));
    const second = harness([finish]);
    await second.runtime.boot();
    stillOpen(id, card);
    const w = await watch(second, id);
    namesCard(await failure(second.runtime.resume(id, PEOPLE)), card);
    namesCard(await failure(second.runtime.prompt(id, "more", PEOPLE)), card);
    stillOpen(id, card);
    await until(() => w.shown(card.id) >= 2, "the card shown after the restart");
    expect(second.fake.opened).toHaveLength(0);

    await run(second.runtime.approve(card.id, "allow", { tokens: 100_000 }, PEOPLE));
    const next = await run(second.runtime.prompt(id, "after the restart", PEOPLE));
    await until(() => store.run(next.id)!.status !== "running", "the run's end");
    expect(store.run(next.id)).toMatchObject({ status: "completed" });
    expect(store.approvals(id).map((a) => a.id)).toEqual([card.id]);
  });

  test("budget_card_nothing_runs_past_the_budget_before_approval", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const used = store.ledger().read(id, "tokens").used;
    const runs = store.runs(id).length;
    for (let i = 0; i < 3; i++) {
      namesCard(await failure(h.runtime.resume(id, PEOPLE, `resume ${i}`)), card);
      namesCard(await failure(h.runtime.prompt(id, `prompt ${i}`, PEOPLE)), card);
      namesCard(await failure(h.runtime.steer(id, `steer ${i}`, PEOPLE)), card);
    }
    // No run, no provider instance, no model turn, nothing charged; the card neither expired nor doubled.
    expect(store.runs(id)).toHaveLength(runs);
    expect(h.fake.opened).toHaveLength(1);
    expect(h.fake.turns).toHaveLength(1);
    expect(store.ledger().read(id, "tokens")).toMatchObject({ used, reserved: 0, limit: 1000 });
    stillOpen(id, card);
    // A deny is an answer too: the session stays stopped, and a resume then runs into the budget itself.
    await run(h.runtime.approve(card.id, "deny", {}, PEOPLE));
    expect(store.approval(card.id)).toMatchObject({ status: "answered", decision: "deny" });
    await run(h.runtime.resume(id, PEOPLE));
    expect((await failure(h.runtime.prompt(id, "more", PEOPLE))).code).toBe("BUDGET_EXCEEDED");
    expect(store.runs(id)).toHaveLength(runs);
    expect(store.ledger().read(id, "tokens").used).toBe(used);
  });

  test("budget_card_a_budget_with_room_again_resumes_and_settles_the_card", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    // The limit raised another way (no card answered): nothing is left to approve.
    store.ledger().raise(id, { tokens: 100_000 });
    const resumed = await run(h.runtime.resume(id, PEOPLE));
    expect(resumed.session.status).toBe("idle");
    expect(store.approval(card.id)).toMatchObject({ status: "expired" });
    const next = await run(h.runtime.prompt(id, "go on", PEOPLE));
    await until(() => store.run(next.id)!.status !== "running", "the run's end");
    expect(store.run(next.id)).toMatchObject({ status: "completed" });
  });
  test("budget_card_opened_by_a_projection_holds_until_its_kind_is_raised", async () => {
    // The stop comes from the gate's projection (`canCall`: used + reserved + projected over the
    // limit) while the ledger's `used` is still below it: the card holds all the same.
    const adapter = FakeAdapter([{ name: "project", turns: [toolTurn("call_1", ["view"])] }, finish]);
    const h = makeRuntime({ store, control }, adapter, { clock });
    cleanups.push(() => h.runtime.close());
    await h.runtime.boot();
    h.tool.hold = true;
    const { session } = await run(h.runtime.start({ projectId: "P1", prompt: "go", budget: { tokens: 1000 } }, PEOPLE, META));
    const id = session.id;
    await until(() => h.tool.waiting().length === 1, "the tool running");
    const gate = adapter.log.opened[0]!.spec.gate!;
    expect(gate.beforeCall({ input: 5000, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0 })).toMatchObject({ ok: false, error: { code: "BUDGET_EXCEEDED", details: { kind: "tokens" } } });
    h.tool.release();
    await until(() => status(id) === "interrupted" && budgetCards(id).length === 1, "the stop after the call in flight");
    const [card] = budgetCards(id);
    expect(card!.subject).toEqual({ kind: "tokens", used: 0, limit: 1000 });
    expect(store.ledger().read(id, "tokens").used).toBeLessThan(1000);

    namesCard(await failure(h.runtime.resume(id, PEOPLE)), card!);
    namesCard(await failure(h.runtime.prompt(id, "more", PEOPLE)), card!);
    stillOpen(id, card!);
    expect(store.runs(id)).toHaveLength(1);
    await run(h.runtime.approve(card!.id, "allow", { tokens: 100_000 }, PEOPLE));
    const next = await run(h.runtime.prompt(id, "go on", PEOPLE));
    await until(() => store.run(next.id)!.status !== "running", "the run's end");
    expect(store.run(next.id)).toMatchObject({ status: "completed" });
    expect(store.approvals(id).map((a) => a.id)).toEqual([card!.id]);
  });

  test("budget_card_of_the_daily_cap_clears_at_the_next_utc_day", async () => {
    const costly: FakeScript = { name: "costly", turns: [[{ emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "dear" }] }, { type: "usage", input: 10, output: 10, cacheRead: 0, cacheWrite: 0, reasoning: 0, costMicros: 2000 }] }]] };
    const h = harness([costly, finish], { defaults: { ...DEFAULT_BUDGET, dailyMoneyMicros: 1000 } });
    await h.runtime.boot();
    const { session } = await run(h.runtime.start({ projectId: "P1", prompt: "go" }, PEOPLE, META));
    const id = session.id;
    await until(() => status(id) === "interrupted" && budgetCards(id).length === 1, "the daily cap's stop");
    const [card] = budgetCards(id);
    expect(card!.subject).toEqual({ kind: "dailyMoney", used: 2000, limit: 1000 });

    const e = await failure(h.runtime.resume(id, PEOPLE));
    namesCard(e, card!);
    // `--add` raises a session's budget, never the server's day: the fix says what clears it.
    expect(e.fix).toContain(`${utcDay(card!.requestedAt)} (UTC)`);
    expect(e.fix).not.toContain("--add");
    namesCard(await failure(h.runtime.prompt(id, "more", PEOPLE)), card!);
    stillOpen(id, card!);
    // The next UTC day has room: the resume goes on and the card, with nothing left to approve, expires.
    clock.advance(DAY_MS);
    expect((await run(h.runtime.resume(id, PEOPLE))).session.status).toBe("idle");
    expect(store.approval(card!.id)).toMatchObject({ status: "expired" });
    const next = await run(h.runtime.prompt(id, "a new day", PEOPLE));
    await until(() => store.run(next.id)!.status !== "running", "the run's end");
    expect(store.run(next.id)).toMatchObject({ status: "completed" });
  });


  test("budget_card_of_the_daily_cap_holds_on_the_next_day_while_another_kind_is_used_up", async () => {
    // A late `result` charged the session's tokens past their limit after the stop (no second card:
    // the run had ended). The next UTC day the card's own kind has room, the session's tokens none.
    const h = harness([costly, finish], daily);
    const { id, card } = await dailyStopped(h, 1000);
    store.ledger().add(id, "tokens", { used: 5000 });
    clock.advance(DAY_MS);
    const w = await watch(h, id);
    const e = await failure(h.runtime.resume(id, PEOPLE));
    expect(e).toMatchObject({ code: "BUDGET_EXCEEDED", details: { approval: card.id, kind: "tokens", used: 5020, limit: 1000 } });
    // The card is a daily one: `--add` alone would read the amount as its own kind; `--kind` names the one to raise.
    expect(e.fix).toContain(`finisherd agent approve ${card.id} allow --kind tokens --add <amount>`);
    expect((await failure(h.runtime.prompt(id, "more", PEOPLE))).details).toMatchObject({ approval: card.id, kind: "tokens" });
    stillOpen(id, card);
    await until(() => w.shown(card.id) >= 2, "the card shown again");
    // Approving it with the tokens raised lets the session run on.
    expect((await run(h.runtime.approve(card.id, "allow", { tokens: 100_000 }, PEOPLE))).session.status).toBe("idle");
    const next = await run(h.runtime.prompt(id, "a new day", PEOPLE));
    await until(() => store.run(next.id)!.status !== "running", "the run's end");
    expect(store.run(next.id)).toMatchObject({ status: "completed" });
    expect(store.approvals(id).map((a) => a.id)).toEqual([card.id]);
  });

  test("budget_card_of_the_daily_cap_holds_on_a_next_day_already_used_up_by_others", async () => {
    const h = harness([costly, finish], daily);
    const { id, card } = await dailyStopped(h);
    clock.advance(DAY_MS);
    // Other sessions spent the new day's money before this one resumes.
    const today = utcDay(clock.now());
    store.ledger().addDaily(today, { used: 1000 });
    const e = await failure(h.runtime.resume(id, PEOPLE));
    expect(e).toMatchObject({ code: "BUDGET_EXCEEDED", details: { approval: card.id, kind: "dailyMoney", used: 1000, limit: 1000 } });
    expect(e.fix).toContain(`${today} (UTC)`);
    expect(e.fix).not.toContain("--add");
    stillOpen(id, card);
    // The day after, with room: the resume goes on and the card expires.
    clock.advance(DAY_MS);
    expect((await run(h.runtime.resume(id, PEOPLE))).session.status).toBe("idle");
    expect(store.approval(card.id)).toMatchObject({ status: "expired" });
  });

  test("budget_card_a_raise_short_of_what_was_used_still_holds_the_card", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    // Raised another way, but still below the 5010 used: the card is still the way back.
    store.ledger().raise(id, { tokens: 100 });
    const e = await failure(h.runtime.resume(id, PEOPLE));
    expect(e).toMatchObject({ code: "BUDGET_EXCEEDED", details: { approval: card.id, kind: "tokens", used: 5010, limit: 1100 } });
    expect(e.fix).toContain(`finisherd agent approve ${card.id} allow --add <amount>`);
    expect(e.fix).not.toContain("--kind");
    stillOpen(id, card);
  });

  test("budget_card_two_concurrent_resumes_are_both_refused", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const [a, b] = await Promise.all([failure(h.runtime.resume(id, PEOPLE)), failure(h.runtime.resume(id, PEOPLE, "go on"))]);
    namesCard(a, card);
    namesCard(b, card);
    stillOpen(id, card);
    expect(store.runs(id)).toHaveLength(1);
    expect(h.fake.opened).toHaveLength(1);
    expect(h.fake.turns).toHaveLength(1);
  });

  test.each([
    ["the resume first", true],
    ["the approval first", false],
  ])("budget_card_a_resume_racing_an_approval (%s)", async (_, resumeFirst) => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const resume = () => Effect.runPromise(Effect.match(h.runtime.resume(id, PEOPLE), { onFailure: (e): FinError | null => e, onSuccess: () => null }));
    const approve = () => run(h.runtime.approve(card.id, "allow", { tokens: 100_000 }, PEOPLE));
    const [resumed, approved] = resumeFirst ? await Promise.all([resume(), approve()]) : await Promise.all([approve(), resume()]).then(([x, y]) => [y, x] as const);
    // One answer, one raise, one resume: the approval's.
    expect(approved.session.status).toBe("idle");
    expect(store.approval(card.id)).toMatchObject({ status: "answered", decision: "allow", consumedAt: expect.any(Number) });
    expect(store.ledger().read(id, "tokens").limit).toBe(101_000);
    // Whichever takes the session's lock first: a resume before the approval is refused naming the
    // card; one after it finds the session idle again, and a plain resume of it changes nothing.
    if (resumed !== null) namesCard(resumed, card);
    expect(status(id)).toBe("idle");
    expect(store.approvals(id).map((a) => a.id)).toEqual([card.id]);
    expect(store.runs(id)).toHaveLength(1);
    const next = await run(h.runtime.prompt(id, "go on", PEOPLE));
    await until(() => store.run(next.id)!.status !== "running", "the run's end");
    expect(store.run(next.id)).toMatchObject({ status: "completed" });
  });

  test("budget_card_a_refusal_writes_no_journal_record_and_no_node", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    await until(() => h.journal.entries.some((e) => e.kind === "approval"), "the card's journal record");
    const journaled = h.journal.entries.length;
    const nodes = store.nodes(id).length;
    const session = store.get(id)!;
    namesCard(await failure(h.runtime.resume(id, PEOPLE)), card);
    namesCard(await failure(h.runtime.resume(id, PEOPLE, "with a prompt")), card);
    namesCard(await failure(h.runtime.prompt(id, "more", PEOPLE)), card);
    namesCard(await failure(h.runtime.steer(id, "more", PEOPLE)), card);
    expect(h.journal.entries).toHaveLength(journaled);
    expect(store.nodes(id)).toHaveLength(nodes);
    expect(store.get(id)).toEqual(session);
    expect(store.approval(card.id)).toEqual(card);
  });
});

// Owner answers 2026-11-15 (§7.3): (1) an `allow` that would leave the budget without room is
// refused `BUDGET_EXCEEDED` naming the card and, per kind still used up, the amount still needed;
// the raise is rolled back, the card stays open and the session where it was; one approval may
// raise several kinds; a `dailyMoney` reading cannot be raised. (2) A budget card never expires
// while its session is held by it.
describe("an approval that would leave the budget without room is refused, the card kept", () => {
  /** The refusal of an `allow` on `card`: it names the card, the reading still used up and what is still needed. */
  function short(e: FinError, card: Approval, reading: object, needed: object): void {
    expect(e).toMatchObject({ code: "BUDGET_EXCEEDED", details: { approval: card.id, ...reading, needed } });
    expect((e.details as { needed?: unknown } | undefined)?.needed).toEqual(needed);
    expect(e.fix).toContain(card.id);
  }

  test("budget_approve_a_raise_too_small_is_refused_with_the_shortfall_and_the_card_stays_answerable", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    await until(() => h.journal.entries.some((e) => e.kind === "approval"), "the card's journal record");
    const journaled = h.journal.entries.length;
    // 5010 used of 1000: a raise of 100 leaves 3911 tokens short.
    const e = await failure(h.runtime.approve(card.id, "allow", { tokens: 100 }, PEOPLE));
    short(e, card, { kind: "tokens", used: 5010, limit: 1100 }, { tokens: 3911 });
    expect(e.message).toContain("3911");
    // The fix is the whole command, with the raise that would do: what was asked plus what is short.
    expect(e.fix).toContain(`finisherd agent approve ${card.id} allow --kind tokens --add 4011`);
    // Rolled back: the limit, the card, the session; no journal record of an answer.
    expect(store.ledger().read(id, "tokens").limit).toBe(1000);
    stillOpen(id, card);
    expect(store.approval(card.id)).toEqual(card);
    expect(h.journal.entries).toHaveLength(journaled);
    // The same card is still the way back: answered with enough, the session resumes.
    const answered = await run(h.runtime.approve(card.id, "allow", { tokens: 4011 }, PEOPLE));
    expect(answered.session.status).toBe("idle");
    expect(answered.approval).toMatchObject({ id: card.id, status: "answered", decision: "allow", consumedAt: expect.any(Number) });
    expect(store.ledger().read(id, "tokens").limit).toBe(5011);
  });

  test("budget_approve_no_raise_at_all_is_refused_naming_the_card_kind", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const e = await failure(h.runtime.approve(card.id, "allow", {}, PEOPLE));
    short(e, card, { kind: "tokens", used: 5010, limit: 1000 }, { tokens: 4011 });
    expect(e.fix).toContain(`finisherd agent approve ${card.id} allow --kind tokens --add 4011`);
    stillOpen(id, card);
  });

  test("budget_approve_the_wrong_kind_is_refused_naming_the_card_kind", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const money = store.ledger().read(id, "money").limit!;
    const e = await failure(h.runtime.approve(card.id, "allow", { moneyMicros: 1_000_000 }, PEOPLE));
    short(e, card, { kind: "tokens", used: 5010, limit: 1000 }, { tokens: 4011 });
    // What was asked is kept in the fix, beside what is short.
    expect(e.fix).toContain(`finisherd agent approve ${card.id} allow --kind tokens --add 4011 --kind money --add 1`);
    expect(store.ledger().read(id, "money").limit).toBe(money);
    stillOpen(id, card);
  });

  test("budget_approve_two_kinds_used_up_one_raised_is_refused_naming_the_other_then_both_resume", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    // The session's money is used up too (a late charge): 12.5 USD of 10.
    const m = store.ledger().read(id, "money");
    store.ledger().add(id, "money", { used: 12_500_000 - m.used });
    const e = await failure(h.runtime.approve(card.id, "allow", { tokens: 100_000 }, PEOPLE));
    short(e, card, { kind: "money", used: 12_500_000, limit: 10_000_000 }, { moneyMicros: 2_500_001 });
    expect(e.message).toContain("2.500001 USD");
    expect(e.fix).toContain(`finisherd agent approve ${card.id} allow --kind tokens --add 100000 --kind money --add 2.500001`);
    expect(store.ledger().read(id, "tokens").limit).toBe(1000);
    stillOpen(id, card);
    // Both kinds at once, in one approval: the session resumes.
    const answered = await run(h.runtime.approve(card.id, "allow", { tokens: 100_000, moneyMicros: 2_500_001 }, PEOPLE));
    expect(answered.session.status).toBe("idle");
    expect(store.ledger().read(id, "tokens").limit).toBe(101_000);
    expect(store.ledger().read(id, "money").limit).toBe(12_500_001);
    expect(store.approvals(id).map((a) => [a.id, a.status])).toEqual([[card.id, "answered"]]);
  });

  test("budget_approve_of_the_daily_cap_is_refused_with_its_notice_until_the_next_utc_day", async () => {
    const h = harness([costly, finish], daily);
    const { id, card } = await dailyStopped(h);
    const tokens = store.ledger().read(id, "tokens").limit;
    for (const add of [{}, { tokens: 100 }]) {
      const e = await failure(h.runtime.approve(card.id, "allow", add, PEOPLE));
      expect(e).toMatchObject({ code: "BUDGET_EXCEEDED", details: { approval: card.id, kind: "dailyMoney", used: 2000, limit: 1000, clearsAt: expect.stringMatching(/T00:00:00/) } });
      expect((e.details as { needed?: unknown } | undefined)?.needed).toEqual({});
      expect(e.fix).toContain("clears at 00:00 UTC");
      expect(e.fix).toContain(`${utcDay(card.requestedAt)} (UTC)`);
      expect(store.ledger().read(id, "tokens").limit).toBe(tokens);
      stillOpen(id, card);
    }
    // The next UTC day the card's own reading has room: the approval goes through and resumes.
    clock.advance(DAY_MS);
    const answered = await run(h.runtime.approve(card.id, "allow", {}, PEOPLE));
    expect(answered.session.status).toBe("idle");
    expect(answered.approval).toMatchObject({ status: "answered", decision: "allow" });
  });

  test("budget_approve_a_daily_card_with_the_tokens_also_used_up_names_both_in_the_fix", async () => {
    const h = harness([costly, finish], daily);
    const { id, card } = await dailyStopped(h, 1000);
    store.ledger().add(id, "tokens", { used: 5000 });
    const e = await failure(h.runtime.approve(card.id, "allow", {}, PEOPLE));
    expect(e).toMatchObject({ code: "BUDGET_EXCEEDED", details: { approval: card.id, kind: "dailyMoney", needed: { tokens: 4021 } } });
    expect(e.fix).toContain("clears at 00:00 UTC");
    expect(e.fix).toContain(`finisherd agent approve ${card.id} allow --kind tokens --add 4021`);
    stillOpen(id, card);
  });

  test("budget_approve_deny_is_unchanged", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    const r = await run(h.runtime.approve(card.id, "deny", {}, PEOPLE));
    expect(r.approval).toMatchObject({ status: "answered", decision: "deny" });
    expect(status(id)).toBe("interrupted");
  });
});

describe("a budget card never expires while its session is held by it", () => {
  test("budget_card_older_than_the_ttl_is_not_expired_while_held", async () => {
    const h = harness([spend, finish]);
    const { id, card } = await stopped(h);
    // A rule card of the same session keeps its TTL.
    const { approval: rule } = store.openApproval({ sessionId: id, kind: "rule", subject: { command: "branch.delete" }, argsHash: "h", expiresAt: clock.now() + 7 * DAY_MS });
    expect(rule.status).toBe("open");
    clock.advance(8 * DAY_MS);
    await h.runtime.sweep();
    expect(store.approval(rule.id)).toMatchObject({ status: "expired" });
    expect(store.approval(card.id)).toMatchObject({ status: "open" });
    // Still the way back: a resume names it, and the answer is taken (not `APPROVAL_EXPIRED`).
    namesCard(await failure(h.runtime.resume(id, PEOPLE)), card);
    const answered = await run(h.runtime.approve(card.id, "allow", { tokens: 100_000 }, PEOPLE));
    expect(answered.session.status).toBe("idle");
    expect(answered.approval).toMatchObject({ status: "answered", decision: "allow" });
  });

  test("budget_card_past_the_ttl_survives_a_restart_and_ends_with_its_session", async () => {
    const first = harness([spend]);
    const { id, card } = await stopped(first);
    await first.runtime.abandon();
    clock.advance(8 * DAY_MS);
    store = new AgentStore(control, dir, clock, systemIds(clock));
    const second = harness([finish]);
    // The boot's sweep of overdue approvals skips it.
    await second.runtime.boot();
    expect(store.approval(card.id)).toMatchObject({ status: "open" });
    // It ends with the session.
    await run(second.runtime.end(id, PEOPLE));
    expect(store.approval(card.id)?.status).not.toBe("open");
  });
});
