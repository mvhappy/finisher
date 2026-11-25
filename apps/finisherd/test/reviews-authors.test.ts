// Review items per author within a branch (arch D42, #307; control-plane spec §8.1, §8.2, §8.4):
// a session's request for its own root opens its author's item; the item covers its author's
// records, and every other record while no other session's record is on the source; its change
// list is planned with the scope's origins (`include`), so another author's record is
// `excluded`/`NOT_INCLUDED` and a dependency on it `dependsOnSkipped`; decide, merge and a
// rejection's drops stay inside the scope; the item's author hands a `changesRequested` item back;
// a shared source is archived only with no writer session live, and at the last writer's end into
// the newest merged item's target (#352). A session reopens an author-less
// item of a branch it made (#353) and adopts its own author-less request of its root from before
// reviews 0003 (#354); re-derivation reads the items again after its plan (#356). Against a real
// fin-node engine and `control.db` (the harness of `reviews-auto-merge.test.ts`).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, ReviewItem, ReviewView } from "@finisher/contracts";
import { type BranchView, type CommittedTx, type ReviewEntry, type ReviewPlan, SCHEMA_VERSION, type WriteGuard } from "@finisher/core-types";
import { Engine } from "@finisher/fin-node";
import { Effect, Fiber } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError, toFinError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { policyCaller, tryAutoMerge } from "../src/reviews/auto-merge.ts";
import { mergeReview, type ReviewMerged } from "../src/reviews/merge.ts";
import { PlanCache, REPLAN_TRIES, type ReviewEngine, scopeOf, snapshotOf } from "../src/reviews/plan.ts";
import { rederive } from "../src/reviews/rederive.ts";
import { makeReviews, type Reviews } from "../src/reviews/service.ts";
import { type Caller, callerOf, principalKey, type ReviewWorkflow } from "../src/reviews/workflow.ts";
import { addAsset } from "./support/ndjson-client.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const SA = "01sessa000000000000000000a";
const SB = "01sessb000000000000000000b";
/** Two co-writers' record authors (`sessionAuthor`). */
const A = `agent:editor:${SA}`;
const B = `agent:fixer:${SB}`;

let tmp: string;
const engines: Engine[] = [];
const controls: ControlStore[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-review-authors-"));
});

afterEach(async () => {
  await Promise.all(engines.splice(0).map((e) => e.close().catch(() => undefined)));
  await Promise.all(controls.splice(0).map((c) => c.close().catch(() => undefined)));
  rmSync(tmp, { recursive: true, force: true });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = (e: Effect.Effect<unknown, FinError>) => Effect.runPromise(Effect.flip(e));
const json = <A>(f: () => Promise<string>): Effect.Effect<A, FinError> => Effect.tryPromise({ try: async () => JSON.parse(await f()) as A, catch: toFinError });

/** The workflow's engine port over a fin-node `Engine` (one project), `include` passed through. */
function engineOf(e: Engine): ReviewEngine {
  return {
    drops: (_p, branch) => Effect.map(json<CommittedTx[]>(() => e.opsSince(branch, 0)), (rs) => rs.filter((r) => r.link?.kind === "drop")),
    resolveBranch: (_p, ref) => json(() => e.resolveBranch(ref)),
    branches: () => json<BranchView[]>(() => e.branches(true)),
    plan: (_p, from, into, include) => json(() => e.reviewPlan(JSON.stringify({ from, into, ...(include === undefined ? {} : { include }) }))),
    write: (_p, op, payload, meta) => {
      const { projectId: _projectId, ...req } = payload as Record<string, unknown>;
      return json(() => e[op](JSON.stringify(req), JSON.stringify(meta)));
    },
  };
}

/** An `asset.add` of its own file below the project folder, with a made-up `fp2` fingerprint named by `txId` (arch D40). */
const asset = (txId: string) => ({ ...addAsset(`$${txId}`, `media/${txId}.mov`), fingerprint: `fp2:${Buffer.from(txId).toString("hex").padEnd(64, "0").slice(0, 64)}` });

interface Fixture {
  readonly e: Engine;
  readonly reviews: Reviews;
  readonly w: ReviewWorkflow;
  /** A second `Reviews` over the same `control.db` and engine: a restart, its plan cache empty. */
  restarted(): Reviews;
  /** The shared branch's id (`shared`, made by A's session credential). */
  readonly shared: string;
  /** The asset `main` holds, as minted (ids carry the device tag). */
  readonly asset: string;
  /** A commit on `branch` by `author`: an asset, or `ops`. */
  commitAs(author: string, txId: string, ops?: unknown[], branch?: string): Promise<CommittedTx>;
}

/** A project whose `main` holds an asset and whose `shared` branch A's session made. */
async function fixture(wrap: (e: ReviewEngine, raw: Engine) => ReviewEngine = (x) => x, clock?: () => number): Promise<Fixture> {
  const root = mkdtempSync(join(tmp, "fx-"));
  mkdirSync(join(root, "sd"));
  mkdirSync(join(root, "control"));
  const e = await Engine.create(join(root, "sd"), join(root, "p"), "Demo", "30");
  engines.push(e);
  const m0 = JSON.parse(await e.commit(JSON.stringify({ txId: "m0", author: "u", branch: "main", baseRev: 0, schemaVersion: SCHEMA_VERSION, ops: [addAsset()] }))) as CommittedTx;
  const assetId = m0.bindings["$a"]!;
  const created = JSON.parse(await e.branchCreate(JSON.stringify({ txId: "b-shared", author: A, name: "shared", from: "main" }))) as { branchInfo: BranchView };
  const shared = created.branchInfo.id;
  const commitAs = async (author: string, txId: string, ops: unknown[] = [asset(txId)], branch = shared) => {
    return JSON.parse(await e.commit(JSON.stringify({ txId, author, branch, baseRev: await e.head(branch), schemaVersion: SCHEMA_VERSION, ops }))) as CommittedTx;
  };
  const control = openControlStore(join(root, "control"), { serverId: "sid-1", checkpoint: false });
  controls.push(control);
  const reviews = makeReviews(control, { engine: wrap(engineOf(e), e), ...(clock === undefined ? {} : { clock }) });
  const restarted = () => makeReviews(control, { engine: wrap(engineOf(e), e) });
  return { e, reviews, w: reviews.workflow, shared, asset: assetId, commitAs, restarted };
}

/** A person (`local`). */
const person = callerOf(LOCAL, { actor: { kind: "user" } }, "socket");

/** A writer session of `root` (what `review.request`'s handler derives from the chain's principal). */
function session(author: string, root: string): Caller {
  const id = author.split(":")[2]!;
  const principal: Principal = { kind: "agent", id, scopes: [], projects: [P], branches: "*", human: false };
  return { ...callerOf(principal, { actor: { kind: "agent", session: id } }, "socket", author), session: { author, root } };
}

const request = async (f: Fixture, c: Caller, source = f.shared) => run(f.w.request(c, { projectId: P, source, title: "Please look" }));
const get = (f: Fixture, item: ReviewItem) => run(f.w.get(item.id)) as Promise<ReviewView & { plan: ReviewPlan }>;
const current = (f: Fixture, item: ReviewItem) => f.reviews.store.get(item.id)!;
const decide = (f: Fixture, item: ReviewItem, decisions: ReadonlyArray<[string, "accept" | "reject" | "pending"]>, extra: object = {}) =>
  f.w.decide(person, { itemId: item.id, expect: current(f, item).snapshot!, decisions: decisions.map(([txId, decision]) => ({ txId, decision })), ...extra });
const merge = (f: Fixture, item: ReviewItem, idemKey: string, extra: { acceptPending?: boolean } = {}) =>
  mergeReview(f.w, person, { itemId: item.id, expect: current(f, item).snapshot!, idemKey, ...extra });
const refresh = (f: Fixture, item: ReviewItem, c: Caller = person) => run(f.w.refresh(c, item.id));

/** The source's entries of `plan`: `[txId, status, reason?]`. */
const listed = (plan: ReviewPlan) => plan.entries.filter((e) => e.branch === plan.sourceHead.branch).map((e) => [e.txId, e.status, ...(e.reason === undefined ? [] : [e.reason])]);

/** Where each source record stands for a plain merge into `main` now. */
async function plain(f: Fixture): Promise<Record<string, string>> {
  const plan = JSON.parse(await f.e.reviewPlan(JSON.stringify({ from: f.shared, into: "main" }))) as ReviewPlan;
  return Object.fromEntries(plan.entries.filter((e) => e.branch === f.shared).map((e) => [e.txId, e.status]));
}

const state = async (f: Fixture, branch: string) => (JSON.parse(await f.e.branches(true)) as BranchView[]).find((b) => b.id === branch)!.state;

describe("scopeOf", () => {
  let seq = 0;
  const entry = (txId: string, author: string, more: Partial<ReviewEntry> = {}): ReviewEntry => ({
    origin: txId,
    txId,
    branch: "src",
    seq: ++seq,
    kind: "edit",
    author,
    opsCount: 1,
    committedAt: 0,
    status: "willMerge",
    ...more,
  });
  const plan = (entries: ReviewEntry[]): ReviewPlan => ({ sourceHead: { branch: "src", seq: 9, hash: "h" }, targetHead: { branch: "main", seq: 1, hash: "t" }, entries, conflicts: [], truncated: false });
  const origins = (s: ReturnType<typeof scopeOf>) => [...s.origins].sort();

  test("an author-less item is the whole branch", () => {
    const s = scopeOf({}, plan([entry("a1", A), entry("b1", B), entry("p1", "local:local")]));
    expect(s.whole).toBe(true);
    expect(origins(s)).toEqual(["a1", "b1", "p1"]);
  });

  test("a sole session author's item covers a person's record, a credential's and a merged copy too", () => {
    const p = plan([entry("a1", A), entry("p1", "local:local"), entry("k1", "agent:01credential0000000000"), entry("m1", "mcp:01m"), entry("c1", "ann", { kind: "merge", origin: "x1" })]);
    const s = scopeOf({ author: A }, p);
    expect(s.whole).toBe(true);
    expect(origins(s)).toEqual(["a1", "k1", "m1", "p1", "x1"]);
    expect(p.entries.every((e) => s.covers(e))).toBe(true);
  });

  test("a truncated plan cannot show the source has one writer: an author's item is strict (#307 re-review)", () => {
    const p = { ...plan([entry("a1", A), entry("p1", "local:local")]), truncated: true };
    const s = scopeOf({ author: A }, p);
    expect(s.whole).toBe(false);
    expect(origins(s)).toEqual(["a1"]);
    expect(scopeOf({}, p).whole).toBe(true);
  });

  test("another session's record on the source makes it strictly its author's", () => {
    const p = plan([entry("a1", A), entry("p1", "local:local"), entry("b1", B), entry("a2", A)]);
    const s = scopeOf({ author: A }, p);
    expect(s.whole).toBe(false);
    expect(origins(s)).toEqual(["a1", "a2"]);
    expect(origins(scopeOf({ author: B }, p))).toEqual(["b1"]);
    // An author with no record there covers nothing.
    expect(origins(scopeOf({ author: "agent:critic:01other" }, p))).toEqual([]);
  });

  test("another session's record on an ancestor does not", () => {
    const s = scopeOf({ author: A }, plan([entry("b0", B, { branch: "parent" }), entry("a1", A), entry("p1", "local:local")]));
    expect(s.whole).toBe(true);
    expect(origins(s)).toEqual(["a1", "b0", "p1"]);
  });

  test("an origin is in a strict scope only when every entry of it is the author's", () => {
    const p = plan([entry("a1", A, { origin: "x" }), entry("b1", B, { origin: "x" }), entry("a2", A)]);
    expect(origins(scopeOf({ author: A }, p))).toEqual(["a2"]);
    expect(origins(scopeOf({ author: B }, p))).toEqual([]);
  });
});

describe("per-author items", () => {
  test("request: a session's own root opens its author's item; a person, another branch or a try get the author-less one", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    const a = await request(f, session(A, f.shared));
    expect(a).toMatchObject({ existing: false, item: { author: A, source: f.shared, target: "main" } });
    const again = await request(f, session(A, f.shared));
    expect(again).toMatchObject({ existing: true, item: { id: a.item.id } });
    const b = await request(f, session(B, f.shared));
    expect(b.item).toMatchObject({ author: B });
    expect(b.item.id).not.toBe(a.item.id);
    const whole = await request(f, person);
    expect(whole.item.author).toBeUndefined();
    expect(new Set([a.item.id, b.item.id, whole.item.id]).size).toBe(3);
    // A session asking for a branch that is not its root (its try) gets the author-less item.
    const onTry = await request(f, session(A, "some-try-of-its-own"));
    expect(onTry).toMatchObject({ existing: true, item: { id: whole.item.id } });
    expect("author" in onTry.item).toBe(false);
  });

  test("get: another author's records are excluded, a dependency on one dependsOnSkipped; decide on one is notInSnapshot", async () => {
    const f = await fixture();
    const inserted = await f.commitAs(A, "a1", [{ op: "clip.insert", id: "$c", track: "t1", at: "0", asset: f.asset, sourceIn: "0", duration: "5" }]);
    await f.commitAs(B, "b1", [{ op: "clip.delete", clip: inserted.bindings["$c"] }]);
    await f.commitAs(A, "a2");
    const a = (await request(f, session(A, f.shared))).item;
    const b = (await request(f, session(B, f.shared))).item;
    const whole = (await request(f, person)).item;
    expect(listed((await get(f, a)).plan)).toEqual([
      ["a1", "willMerge"],
      ["b1", "excluded", "NOT_INCLUDED"],
      ["a2", "willMerge"],
    ]);
    const bView = await get(f, b);
    expect(listed(bView.plan)).toEqual([
      ["a1", "excluded", "NOT_INCLUDED"],
      ["b1", "dependsOnSkipped", "DEPENDS_ON_SKIPPED"],
      ["a2", "excluded", "NOT_INCLUDED"],
    ]);
    expect(bView.plan.entries.find((e) => e.txId === "b1")?.blame).toBe("a1");
    expect(listed((await get(f, whole)).plan)).toEqual([
      ["a1", "willMerge"],
      ["b1", "willMerge"],
      ["a2", "willMerge"],
    ]);
    // Decisions name only the item's own origins.
    for (const [item, other] of [[a, "b1"], [b, "a1"]] as const) {
      const refused = await fail(decide(f, item, [[other, "accept"]]));
      expect(refused).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "notInSnapshot", txId: other } });
    }
    // B's record cannot merge without A's: the merge says so, and how to get past it.
    await run(decide(f, b, [["b1", "accept"]]));
    const conflict = await fail(merge(f, b, "mb"));
    expect(conflict.code).toBe("REVIEW_HAS_CONFLICTS");
    expect(conflict.fix).toMatch(/merge the other author's review first, or review the whole branch/);
    expect(conflict.details).toMatchObject({ conflicts: [{ txId: "b1", reason: "DEPENDS_ON_SKIPPED" }] });
    // The whole branch merges.
    expect([...(await run(merge(f, whole, "mw", { acceptPending: true }))).merge.merged].sort()).toEqual(["a1", "a2", "b1"]);
  });

  test("merge: include, pending, requireReview and nothingAccepted are the author's; after A's merge B's and the author-less items still work", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    await f.commitAs(A, "a2");
    await f.commitAs("ann", "p1");
    const a = (await request(f, session(A, f.shared))).item;
    const b = (await request(f, session(B, f.shared))).item;
    f.reviews.store.setPolicy(P, { protected: ["main"], requireReview: true, autoMerge: { enabled: false } });
    expect(await fail(merge(f, a, "ma", { acceptPending: true }))).toMatchObject({ code: "REVIEW_UNDECIDED", details: { pending: 2 } });
    await run(decide(f, a, [["a1", "accept"]]));
    expect(await fail(merge(f, a, "ma", { acceptPending: true }))).toMatchObject({ code: "REVIEW_UNDECIDED", details: { pending: 1 } });
    f.reviews.store.setPolicy(P, { protected: ["main"], requireReview: false, autoMerge: { enabled: false } });
    // Nothing of B's accepted, and not merging pending: not a merge.
    expect(await fail(merge(f, b, "mb0"))).toMatchObject({ code: "REVIEW_UNDECIDED", details: { pending: 1, reason: "nothingAccepted" } });
    const merged: ReviewMerged = await run(merge(f, a, "ma", { acceptPending: true }));
    expect([...merged.merge.merged].sort()).toEqual(["a1", "a2"]);
    expect([...(merged.merge.notIncluded ?? [])].sort()).toEqual(["b1", "p1"]);
    expect(merged.archived).toBe(false);
    expect(await plain(f)).toEqual({ a1: "alreadyPresent", b1: "willMerge", a2: "alreadyPresent", p1: "willMerge" });
    // B's item, refreshed: its record alone.
    const bNow = await refresh(f, b, session(B, f.shared));
    expect(listed(bNow.plan!)).toEqual([
      ["a1", "alreadyPresent"],
      ["b1", "willMerge"],
      ["a2", "alreadyPresent"],
      ["p1", "excluded", "NOT_INCLUDED"],
    ]);
    expect((await run(merge(f, b, "mb", { acceptPending: true }))).merge.merged).toEqual(["b1"]);
    // The person's record reaches main through an author-less item.
    const whole = (await request(f, person)).item;
    expect(listed((await get(f, whole)).plan).filter(([, s]) => s !== "alreadyPresent")).toEqual([["p1", "willMerge"]]);
    const last = await run(merge(f, whole, "mw", { acceptPending: true }));
    expect(last.merge.merged).toEqual(["p1"]);
    // Nothing left and no writer port bound (no live writer known): archived, today's rule.
    expect(last.archived).toBe(true);
  });

  test("a sole writer's item covers a person's record until another session writes the branch; decisions that left the scope are ignored", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs("ann", "p1");
    const a = (await request(f, session(A, f.shared))).item;
    expect(listed((await get(f, a)).plan)).toEqual([
      ["a1", "willMerge"],
      ["p1", "willMerge"],
    ]);
    await run(decide(f, a, [["p1", "accept"]]));
    // A co-writer's record lands: A's item, refreshed, is strictly A's.
    await f.commitAs(B, "b1");
    const now = await refresh(f, a, session(A, f.shared));
    expect(listed(now.plan!)).toEqual([
      ["a1", "willMerge"],
      ["p1", "excluded", "NOT_INCLUDED"],
      ["b1", "excluded", "NOT_INCLUDED"],
    ]);
    const merged = await run(merge(f, a, "ma", { acceptPending: true }));
    expect(merged.merge.merged).toEqual(["a1"]);
    expect(await plain(f)).toEqual({ a1: "alreadyPresent", p1: "willMerge", b1: "willMerge" });
  });

  test("close rejected drops only the author's records", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    await f.commitAs("ann", "p1");
    const a = (await request(f, session(A, f.shared))).item;
    const closed = await run(f.w.close(person, { itemId: a.id, state: "rejected" }));
    expect(closed.item.state).toBe("rejected");
    expect(await plain(f)).toEqual({ a1: "dropped", b1: "willMerge", p1: "willMerge" });
  });

  test("heads that move between the two plans are planned again, then REVIEW_STALE {reason: replan}", async () => {
    let moves = 0;
    let limited = 0;
    let n = 0;
    const f = await fixture((engine, raw) => ({
      ...engine,
      plan: (p, from, into, include) =>
        include === undefined
          ? engine.plan(p, from, into)
          : Effect.flatMap(
              Effect.promise(async () => {
                limited++;
                if (moves-- > 0) await raw.commit(JSON.stringify({ txId: `moved-${++n}`, author: "ann", branch: from, baseRev: await raw.head(from), schemaVersion: SCHEMA_VERSION, ops: [asset(`moved-${n}`)] }));
              }),
              () => engine.plan(p, from, into, include),
            ),
    }));
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    // The source moves once: planned again, and the item opens at the heads both plans saw.
    moves = 1;
    const a = (await request(f, session(A, f.shared))).item;
    expect(limited).toBe(2);
    expect(a.snapshot!.sourceSeq).toBe(await f.e.head(f.shared));
    expect(listed((await get(f, a)).plan).map(([t]) => t)).toEqual(["a1", "b1", "moved-1"]);
    // It keeps moving: after REPLAN_TRIES the request is REVIEW_STALE and nothing opens.
    moves = Number.POSITIVE_INFINITY;
    limited = 0;
    const stale = await fail(f.w.request(session(B, f.shared), { projectId: P, source: f.shared, title: "t" }));
    expect(stale).toMatchObject({ code: "REVIEW_STALE", details: { reason: "replan" } });
    expect(limited).toBe(REPLAN_TRIES);
    expect(f.reviews.store.findOpen(P, "branchReview", f.shared, "main", B)).toBeUndefined();
    // A rejection on A's item while the source keeps moving: its drop is written and the decision
    // answered; the snapshot does not follow the drop (the heads were never still), so it is stale.
    const view = await run(decide(f, a, [["a1", "reject"]]));
    expect(view.decisions.map((d) => [d.txId, d.decision])).toEqual([["a1", "reject"]]);
    expect(view.stale).toBe(true);
    expect((await plain(f)).a1).toBe("dropped");
  });

  test("reopen: the item's author hands a changesRequested item back, a co-writer does not", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    // A's item, opened under another principal (what `requestedBy` says is not A's session).
    const opener: Caller = { ...session("agent:editor:01opener00000000000000000", f.shared), session: { author: A, root: f.shared } };
    const a = (await request(f, opener)).item;
    expect(a).toMatchObject({ author: A, requestedBy: { principal: "agent:01opener00000000000000000" } });
    await run(decide(f, a, [], { requestChanges: {} }));
    expect(current(f, a).state).toBe("changesRequested");
    // B's refresh of A's item re-plans it but leaves it with A; B's request is B's own item.
    expect((await refresh(f, a, session(B, f.shared))).item.state).toBe("changesRequested");
    const b = await request(f, session(B, f.shared));
    expect(b.item.id).not.toBe(a.id);
    expect(current(f, a).state).toBe("changesRequested");
    // A asks again: its item is handed back.
    const again = await request(f, session(A, f.shared));
    expect(again).toMatchObject({ existing: true, item: { id: a.id, state: "open" } });
  });
});

describe("archive after a merge (arch D42)", () => {
  /** Merges everything of `shared` through an author-less item; whether the source was archived. */
  async function mergeAll(f: Fixture): Promise<boolean> {
    const whole = (await request(f, person)).item;
    const merged = await run(merge(f, whole, `m-${whole.id}`, { acceptPending: true }));
    expect(Object.values(await plain(f)).every((s) => s === "alreadyPresent")).toBe(true);
    return merged.archived;
  }

  test("a sole writer's branch is archived while its session is live (the single-author rule)", async () => {
    const f = await fixture();
    f.w.bindWriters(() => [A]);
    await f.commitAs(A, "a1");
    const a = (await request(f, session(A, f.shared))).item;
    expect((await run(merge(f, a, "ma", { acceptPending: true }))).archived).toBe(true);
    expect(await state(f, f.shared)).toBe("archived");
  });

  test("a shared branch with a live writer is not archived; with none it is", async () => {
    const live = await fixture();
    const asked: Array<[string, string]> = [];
    live.w.bindWriters((projectId, branch) => (asked.push([projectId, branch]), [B]));
    await live.commitAs(A, "a1");
    await live.commitAs(B, "b1");
    expect(await mergeAll(live)).toBe(false);
    expect(await state(live, live.shared)).not.toBe("archived");
    expect(asked).toEqual([[P, live.shared]]);
    const none = await fixture();
    none.w.bindWriters(() => []);
    await none.commitAs(A, "a1");
    await none.commitAs(B, "b1");
    expect(await mergeAll(none)).toBe(true);
  });

  test("two live writers make a branch shared even when one wrote nothing; an unbound port is no writers", async () => {
    const f = await fixture();
    f.w.bindWriters(() => [A, B]);
    await f.commitAs(A, "a1");
    expect(await mergeAll(f)).toBe(false);
    const unbound = await fixture();
    await unbound.commitAs(A, "a1");
    await unbound.commitAs(B, "b1");
    expect(await mergeAll(unbound)).toBe(true);
  });
});

describe("archive at the last writer's end (#352)", () => {
  /** The `branchSet` records on `main` (the shared branch's parent): `[txId, author]`. */
  const branchSets = async (f: Fixture) =>
    (JSON.parse(await f.e.opsSince("main", 0)) as CommittedTx[]).filter((r) => r.link?.kind === "branchSet").map((r) => [r.tx.txId, r.tx.author]);

  /**
   * `shared` (A's `a1`) reviewed into `main` and into `other` with B live, so neither merge
   * archives it: both items opened first, in one order, and merged in the opposite order (a
   * controlled clock), so `createdAt` and `closedAt` disagree on the newest; then A's `a2`, merged
   * plainly into `other` alone; B ended. `lastInto` is the target of the item closed last.
   */
  async function twoTargets(lastInto: "main" | "other", wrap?: (e: ReviewEngine) => ReviewEngine): Promise<Fixture> {
    let now = 1_800_000_000_000;
    const f = await fixture(wrap, () => ++now);
    f.w.bindWriters(() => [B]);
    const other = (JSON.parse(await f.e.branchCreate(JSON.stringify({ txId: "b-other", author: "ann", name: "other", from: "main" }))) as { branchInfo: BranchView }).branchInfo.id;
    await f.commitAs(A, "a1");
    const closing = lastInto === "main" ? [other, "main"] : ["main", other];
    const items: ReviewItem[] = [];
    // Opened in the reverse of the closing order: the newest created is the first closed.
    for (const into of [...closing].reverse()) items.push((await run(f.w.request(person, { projectId: P, source: f.shared, into, title: "Please look" }))).item);
    for (const item of [...items].reverse()) expect((await run(merge(f, item, `m-${item.target}`, { acceptPending: true }))).archived).toBe(false);
    const [first, last] = closing.map((t) => current(f, items.find((i) => i.target === t)!));
    expect(first!.createdAt).toBeGreaterThan(last!.createdAt);
    expect(last!.closedAt).toBeGreaterThan(first!.closedAt!);
    await f.commitAs(A, "a2");
    await f.e.merge(JSON.stringify({ txId: "plain", author: "ann", from: f.shared, into: other }));
    f.w.bindWriters(() => []);
    return f;
  }

  test("the target of the item merged last decides, not the newest created nor the fork parent", async () => {
    // Merged into `other` last, which holds everything: archived, though `main` lacks `a2`.
    const writes: unknown[] = [];
    const last = await twoTargets("other", (e) => ({ ...e, write: (p, op, payload, meta) => (op === "branchSet" && writes.push(meta), e.write(p, op, payload, meta)) }));
    expect(await run(last.w.archiveFinished(P, last.shared, SA))).toBe(true);
    expect(await state(last, last.shared)).toBe("archived");
    // Merged into `main` last, which lacks `a2`: kept.
    const kept = await twoTargets("main");
    expect(await run(kept.w.archiveFinished(P, kept.shared, SA))).toBe(false);
    expect(await state(kept, kept.shared)).not.toBe("archived");
    expect(await branchSets(kept)).toEqual([]);
    // The system's record, a `system` actor of the ended session, a guard allowing the root alone.
    expect(await branchSets(last)).toEqual([[`${SA}.end.archive`, "system:finisherd"]]);
    expect(writes).toEqual([{ actor: { kind: "system", session: SA }, guard: { allowBranches: [last.shared], denyBranches: ["main"] } }]);
  });

  type Gate = () => Promise<"fail" | void>;
  /** One-shot gates around the engine: each runs once, at the first call that reaches it. */
  interface Gates {
    beforePlan?: Gate;
    afterPlan?: Gate;
    afterBranches?: Gate;
    beforeArchive?: Gate;
    afterArchive?: Gate;
  }
  const isArchive = (op: string, payload: unknown) => op === "branchSet" && String((payload as { txId?: unknown }).txId).endsWith(".end.archive");

  /**
   * A fixture whose `shared` (A's `a1`) was merged into `main` with B live (not archived), B then
   * ended; the engine's gates, and who observed an archive.
   */
  async function gated(merged = true) {
    const gates: Gates = {};
    const hook = (k: keyof Gates) =>
      Effect.suspend(() => {
        const g = gates[k];
        delete gates[k];
        return g === undefined ? Effect.void : Effect.flatMap(Effect.promise(g), (r) => (r === "fail" ? Effect.fail(finError("INTERNAL", `gated ${k}`, {})) : Effect.void));
      });
    const f = await fixture((e) => ({
      ...e,
      plan: (p, from, into, include) => Effect.andThen(hook("beforePlan"), Effect.tap(e.plan(p, from, into, include), () => hook("afterPlan"))),
      branches: (p) => Effect.tap(e.branches(p), () => hook("afterBranches")),
      write: (p, op, payload, meta) => (isArchive(op, payload) ? Effect.andThen(hook("beforeArchive"), Effect.tap(e.write(p, op, payload, meta), () => hook("afterArchive"))) : e.write(p, op, payload, meta)),
    }));
    f.w.bindWriters(() => [B]);
    await f.commitAs(A, "a1");
    if (merged) {
      const { item } = await request(f, person);
      expect((await run(merge(f, item, "m1", { acceptPending: true }))).archived).toBe(false);
    }
    f.w.bindWriters(() => []);
    const observed: Array<string | undefined> = [];
    const observe = f.w.observeArchived.bind(f.w);
    f.w.observeArchived = (p, b, by, confirmed) => (observed.push(by), observe(p, b, by, confirmed));
    /** Gate `k`: resolves `reached` when it is hit, holds the call until `release` (`"fail"` fails it). */
    const pause = (k: keyof Gates) => {
      let reached!: () => void;
      let release!: (r?: "fail") => void;
      const at = new Promise<void>((r) => (reached = r));
      const held = new Promise<"fail" | void>((r) => (release = r));
      gates[k] = () => (reached(), held);
      return { reached: at, release };
    };
    return { f, gates, observed, pause };
  }
  const end = (f: Fixture, s = SA) => run(f.w.archiveFinished(P, f.shared, s));
  const tick = () => new Promise((r) => setTimeout(r, 20));

  test("a commit to the root after the end's plan: fin-store refuses the archive (headMoved), nothing to undo", async () => {
    const { f, gates, observed } = await gated();
    gates.afterPlan = async () => {
      await f.commitAs(A, "a2");
    };
    expect(await end(f)).toBe(false);
    expect(await state(f, f.shared)).not.toBe("archived");
    expect(await branchSets(f)).toEqual([]);
    expect(observed).toEqual([]);
  });

  test("a request mid-plan while the end runs: the end does not archive, the item opens on an active root", async () => {
    const { f, observed, pause } = await gated();
    const gate = pause("beforePlan");
    const asked = request(f, person);
    await gate.reached;
    expect(await end(f)).toBe(false);
    gate.release();
    expect((await asked).item.state).toBe("open");
    expect(await state(f, f.shared)).not.toBe("archived");
    expect(await branchSets(f)).toEqual([]);
    expect(observed).toEqual([]);
  });

  test("a request that starts during the archive write waits, then finds the root archived", async () => {
    const { f, observed, pause } = await gated();
    const gate = pause("beforeArchive");
    const ended = end(f);
    await gate.reached;
    let settled = false;
    const asked = fail(f.w.request(person, { projectId: P, source: f.shared, title: "Please look" })).finally(() => (settled = true));
    await tick();
    expect(settled).toBe(false);
    gate.release();
    expect(await ended).toBe(true);
    expect(await asked).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "archived" } });
    expect(observed).toEqual(["system:finisherd"]);
    expect(f.w.marks.held(P, f.shared)).toBe(false);
  });

  test("a request waiting on an archive whose write fails then opens its item on the active root", async () => {
    const { f, pause } = await gated();
    const gate = pause("beforeArchive");
    const ended = fail(f.w.archiveFinished(P, f.shared, SA));
    await gate.reached;
    const asked = request(f, person);
    await tick();
    gate.release("fail");
    expect((await ended).message).toBe("gated beforeArchive");
    expect((await asked).item.state).toBe("open");
    expect(await state(f, f.shared)).not.toBe("archived");
  });

  test("an item opened between the end's first read and its last step: not archived", async () => {
    const { f, gates, observed } = await gated();
    let opened: ReviewItem | undefined;
    gates.afterPlan = async () => void (opened = (await request(f, person)).item);
    expect(await end(f)).toBe(false);
    expect(opened?.state).toBe("open");
    expect(await state(f, f.shared)).not.toBe("archived");
    expect(await branchSets(f)).toEqual([]);
    expect(observed).toEqual([]);
  });

  test("a re-derivation across the archive reads the branch again under its mark: no item on the archived root", async () => {
    const { f, gates } = await gated(false);
    // Reviewed into `other` alone: `main`, the fork parent, still lacks `a1`.
    const other = await branchOf(f, "other", "ann", "main");
    f.w.bindWriters(() => [B]);
    const { item } = await run(f.w.request(person, { projectId: P, source: f.shared, into: other, title: "Please look" }));
    await run(merge(f, item, "m-other", { acceptPending: true }));
    f.w.bindWriters(() => []);
    // A later record keeps it active (`merged` once all of it is merged somewhere): re-derivation
    // lists it so, then the record reaches `other` and the end archives the root.
    await f.commitAs(A, "a2");
    expect(await state(f, f.shared)).toBe("active");
    let archived: boolean | undefined;
    gates.afterBranches = async () => {
      await f.e.merge(JSON.stringify({ txId: "plain", author: "ann", from: f.shared, into: other }));
      archived = await end(f);
    };
    expect(await run(rederive(f.w, P))).toEqual([]);
    expect(archived).toBe(true);
    expect(await state(f, f.shared)).toBe("archived");
    expect(f.reviews.store.list(P, { kind: "branchReview" }).filter((i) => i.target === "main")).toEqual([]);
  });

  test("a person's restore before a replay of the end: false, nothing observed, conflict items stay open", async () => {
    const { f, observed } = await gated();
    expect(await end(f)).toBe(true);
    await f.e.branchSet(JSON.stringify({ txId: "ann-restore", author: "ann", branch: f.shared, archived: false }));
    observed.length = 0;
    const conflict = f.reviews.store.open({ projectId: P, kind: "mergeConflict", source: f.shared, target: "main", title: "Conflicts", requestedBy: { principal: "u" }, subject: { conflicts: [] } });
    // The same key: fin-store answers the stored record, and the root stays restored.
    expect(await end(f)).toBe(false);
    expect(await state(f, f.shared)).not.toBe("archived");
    expect(observed).toEqual([]);
    expect(current(f, conflict).state).toBe("open");
  });

  test("a failing read after the write fails the end's check, leaves the root archived and observes nothing", async () => {
    const { f, gates, observed } = await gated();
    gates.afterArchive = async () => void (gates.afterBranches = async () => "fail");
    expect((await fail(f.w.archiveFinished(P, f.shared, SA))).message).toBe("gated afterBranches");
    expect(await state(f, f.shared)).toBe("archived");
    expect(observed).toEqual([]);
    expect(f.w.marks.held(P, f.shared)).toBe(false);
  });

  test("a failed or interrupted request releases its mark: the root's sweep then archives it (#367)", async () => {
    const swept = async (f: Fixture) => {
      await f.w.sweeps.settled();
      expect(f.w.marks.held(P, f.shared)).toBe(false);
      expect(await state(f, f.shared)).toBe("archived");
      const merged = f.reviews.store.list(P, { state: "merged" })[0]!;
      expect(await branchSets(f)).toEqual([[`${merged.id}.sweep.archive`, "system:finisherd"]]);
    };
    const failed = await gated();
    failed.gates.beforePlan = async () => "fail";
    expect((await fail(failed.f.w.request(person, { projectId: P, source: failed.f.shared, title: "Please look" }))).message).toBe("gated beforePlan");
    await swept(failed.f);
    const cut = await gated();
    const gate = cut.pause("beforePlan");
    const fiber = Effect.runFork(cut.f.w.request(person, { projectId: P, source: cut.f.shared, title: "Please look" }));
    await gate.reached;
    expect(cut.f.w.marks.held(P, cut.f.shared)).toBe(true);
    await Effect.runPromise(Fiber.interrupt(fiber));
    await swept(cut.f);
  });

  test("two ends that both pass the plan before either writes archive it once", async () => {
    const { f, gates, observed } = await gated();
    await f.commitAs(B, "b1");
    // B's record merged too, so both ends see nothing left.
    f.w.bindWriters(() => [B]);
    const { item } = await request(f, person);
    await run(merge(f, item, "m2", { acceptPending: true }));
    f.w.bindWriters(() => []);
    let arrived = 0;
    let open!: () => void;
    const barrier = new Promise<void>((r) => (open = r));
    const both: Gate = async () => {
      if (++arrived === 2) open();
      else gates.afterPlan = both;
      await barrier;
    };
    gates.afterPlan = both;
    const answers = await Promise.all([end(f, SA), end(f, SB)]);
    expect(arrived).toBe(2);
    expect([...answers].sort()).toEqual([false, true]);
    expect(await state(f, f.shared)).toBe("archived");
    expect((await branchSets(f)).map(([, author]) => author)).toEqual(["system:finisherd"]);
    expect(observed).toEqual(["system:finisherd"]);
  });

  test("a root a person archived is not written again, and the system observes no archive", async () => {
    const f = await fixture();
    f.w.bindWriters(() => [B]);
    await f.commitAs(A, "a1");
    const { item } = await request(f, person);
    expect((await run(merge(f, item, "m1", { acceptPending: true }))).archived).toBe(false);
    await f.e.branchSet(JSON.stringify({ txId: "ann-archive", author: "ann", branch: f.shared, archived: true }));
    f.w.bindWriters(() => []);
    const observed: Array<string | undefined> = [];
    const observe = f.w.observeArchived.bind(f.w);
    f.w.observeArchived = (p, b, by, confirmed) => (observed.push(by), observe(p, b, by, confirmed));
    expect(await run(f.w.archiveFinished(P, f.shared, SA))).toBe(false);
    expect(observed).toEqual([]);
    expect(await branchSets(f)).toEqual([["ann-archive", "ann"]]);
  });

  test("a live writer, an open item of any author, or no merged item keeps it; a person's branch is never archived", async () => {
    const f = await fixture();
    f.w.bindWriters(() => [B]);
    await f.commitAs(A, "a1");
    // No merged item yet.
    expect(await run(f.w.archiveFinished(P, f.shared, SA))).toBe(false);
    const { item } = await request(f, person);
    await run(merge(f, item, "m1", { acceptPending: true }));
    // B is live.
    expect(await run(f.w.archiveFinished(P, f.shared, SA))).toBe(false);
    // B's own item is open (it lists nothing open).
    const theirs = (await request(f, session(B, f.shared))).item;
    f.w.bindWriters(() => []);
    expect(await run(f.w.archiveFinished(P, f.shared, SA))).toBe(false);
    await run(f.w.close(person, { itemId: theirs.id, state: "dismissed" }));
    expect(await run(f.w.archiveFinished(P, f.shared, SA))).toBe(true);
    // A person's branch, fully merged by a review: never archived (as at a merge).
    const g = await fixture();
    const own = await branchOf(g, "own", "ann", "main");
    const mine = (await request(g, person, own)).item;
    await run(merge(g, mine, "m2", { acceptPending: true }));
    expect(await run(g.w.archiveFinished(P, own, SA))).toBe(false);
    expect(await state(g, own)).not.toBe("archived");
  });
});

describe("auto merge of an author's item (#307 review)", () => {
  test("a branch that keeps moving while the item is planned again is refused replanNeeded, never a trigger failure", async () => {
    let moves = 0;
    let n = 0;
    const f = await fixture((engine, raw) => ({
      ...engine,
      plan: (p, from, into, include) =>
        include === undefined
          ? engine.plan(p, from, into)
          : Effect.flatMap(
              Effect.promise(async () => {
                if (moves-- > 0) await raw.commit(JSON.stringify({ txId: `moved-${++n}`, author: "ann", branch: from, baseRev: await raw.head(from), schemaVersion: SCHEMA_VERSION, ops: [asset(`moved-${n}`)] }));
              }),
              () => engine.plan(p, from, into, include),
            ),
    }));
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    const a = (await request(f, session(A, f.shared))).item;
    f.reviews.store.setPolicy(P, { protected: ["main"], requireReview: false, autoMerge: { enabled: true } }, "console:console");
    const snapshot = current(f, a).snapshot!;
    const verdicts = { verdicts: () => [{ kind: "qa" as const, pass: true, verdictId: "qa1", snapshot, at: 1 }, { kind: "critic" as const, pass: true, verdictId: "cr1", snapshot, at: 2 }] };
    // After a restart the judged list is planned again; the branch moves every time.
    moves = Number.POSITIVE_INFINITY;
    const head = await f.e.head("main");
    const r = await run(tryAutoMerge(a.id, SA, { reviews: f.restarted(), verdicts, available: true, audit: { append: () => undefined } }));
    expect(r).toEqual({ merged: false, reason: "replanNeeded" });
    expect(await f.e.head("main")).toBe(head);
  });
});

describe("one strictness for every reader (#307 review)", () => {
  test("after a co-writer's first record and an eviction, get, decide and merge agree a person's record is out of scope", async () => {
    const f = await fixture();
    const recorded = [SA];
    f.w.bindWriters(() => [A], (p, b) => (p === P && b === f.shared ? recorded : []));
    await f.commitAs(A, "a1");
    await f.commitAs("ann", "p1");
    const a = (await request(f, session(A, f.shared))).item;
    // A sole writer's item: the person's record is A's to review, and is accepted.
    expect(listed((await get(f, a)).plan)).toEqual([
      ["a1", "willMerge"],
      ["p1", "willMerge"],
    ]);
    await run(decide(f, a, [["a1", "accept"], ["p1", "accept"]]));
    // B's first record, above the snapshot; the plan cache is gone (a restart).
    await f.commitAs(B, "b1");
    recorded.push(SB);
    // The snapshot's cached list was planned whole: read again under the scope now.
    expect(listed((await get(f, a)).plan)).toEqual([
      ["a1", "willMerge"],
      ["p1", "excluded", "NOT_INCLUDED"],
    ]);
    const r = f.restarted();
    r.workflow.bindWriters(() => [A], (p, b) => (p === P && b === f.shared ? recorded : []));
    const view = (await run(r.workflow.get(a.id))) as ReviewView & { plan: ReviewPlan };
    expect(view.stale).toBe(true);
    expect(listed(view.plan)).toEqual([
      ["a1", "willMerge"],
      ["p1", "excluded", "NOT_INCLUDED"],
    ]);
    const snapshot = current(f, a).snapshot!;
    const refused = await fail(r.workflow.decide(person, { itemId: a.id, expect: snapshot, decisions: [{ txId: "p1", decision: "accept" }] }));
    expect(refused).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "notInSnapshot", txId: "p1" } });
    const merged = await run(mergeReview(r.workflow, person, { itemId: a.id, expect: snapshot, idemKey: "ma" }));
    expect(merged.merge.merged).toEqual(["a1"]);
    expect(await plain(f)).toEqual({ a1: "alreadyPresent", p1: "willMerge", b1: "willMerge" });
  });

  test("without the port the plan alone decides, the same way for every reader", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs("ann", "p1");
    const a = (await request(f, session(A, f.shared))).item;
    await f.commitAs(B, "b1");
    const r = f.restarted();
    const view = (await run(r.workflow.get(a.id))) as ReviewView & { plan: ReviewPlan };
    // B's record is above the snapshot: the item, cut there, holds no other session's record.
    expect(listed(view.plan)).toEqual([
      ["a1", "willMerge"],
      ["p1", "willMerge"],
    ]);
    const snapshot = current(f, a).snapshot!;
    await run(r.workflow.decide(person, { itemId: a.id, expect: snapshot, decisions: [{ txId: "p1", decision: "accept" }, { txId: "a1", decision: "accept" }] }));
    expect([...(await run(mergeReview(r.workflow, person, { itemId: a.id, expect: snapshot, idemKey: "ma" }))).merge.merged].sort()).toEqual(["a1", "p1"]);
  });
});

describe("a rewind that swaps in another author's record (#307 review)", () => {
  test("an origin the item listed as A's and now B's: accept, merge and reject are REVIEW_STALE {scopeChanged}; nothing is written", async () => {
    let rewound = false;
    // The source rewound and remade at the same seq: B's cherry-pick of x where A's was.
    const f = await fixture((engine) => ({
      ...engine,
      plan: (p, from, into, include) =>
        Effect.map(engine.plan(p, from, into, include), (plan) =>
          rewound ? { ...plan, entries: plan.entries.map((e) => (e.origin === "x" ? { ...e, author: B, txId: "b-pick" } : e)) } : plan,
        ),
    }));
    await f.e.branchCreate(JSON.stringify({ txId: "b-other", author: "ann", name: "other", from: "main" }));
    await f.commitAs("ann", "x", [asset("x")], "other");
    await f.commitAs(A, "a1");
    await f.e.cherryPick(JSON.stringify({ txId: "a-pick", author: A, origin: "x", into: f.shared }));
    await f.commitAs(B, "b1");
    f.w.bindWriters(() => [A, B], () => [SA, SB]);
    const a = (await request(f, session(A, f.shared))).item;
    expect(listed((await get(f, a)).plan)).toEqual([
      ["a1", "willMerge"],
      ["a-pick", "willMerge"],
      ["b1", "excluded", "NOT_INCLUDED"],
    ]);
    await run(decide(f, a, [["a1", "accept"], ["x", "accept"]]));
    rewound = true;
    const head = await f.e.head("main");
    // The cached list (same seqs) still says x is A's.
    expect((await get(f, a)).stale).toBe(false);
    const stale = { code: "REVIEW_STALE", details: { reason: "scopeChanged", itemId: a.id, txIds: ["x"] } };
    expect(await fail(merge(f, a, "ma"))).toMatchObject(stale);
    expect(await fail(decide(f, a, [["x", "accept"]]))).toMatchObject(stale);
    expect(await fail(decide(f, a, [["x", "reject"]]))).toMatchObject(stale);
    expect(await f.e.head("main")).toBe(head);
    expect(current(f, a).state).toBe("open");
    expect(f.reviews.store.decisions(a.id).get("x")?.decision).toBe("accept");
  });
});

describe("archive races (#307 review)", () => {
  test("a co-writer recorded between the archive's read and its write: the branch is unarchived and archived is false", async () => {
    const live: string[] = [];
    const writes: string[] = [];
    const f = await fixture((engine) => ({
      ...engine,
      write: (p, op, payload, meta) => {
        const req = payload as { txId?: string; archived?: boolean };
        if (op === "branchSet") writes.push(`${req.txId}:${req.archived}`);
        // The archive paused after its read: a co-writer joins the root meanwhile.
        if (op === "branchSet" && req.archived === true) live.push(B);
        return engine.write(p, op, payload, meta);
      },
    }));
    f.w.bindWriters(() => [...live]);
    await f.commitAs(A, "a1");
    const a = (await request(f, session(A, f.shared))).item;
    const merged = await run(merge(f, a, "ma", { acceptPending: true }));
    expect(merged.archived).toBe(false);
    expect(await state(f, f.shared)).not.toBe("archived");
    expect(writes).toEqual(["ma.archive:true", "ma.unarchive:false"]);
  });

  test("a restore that fails leaves archived true; the same key's retry never un-archives (#307 re-review)", async () => {
    const live: string[] = [];
    const writes: string[] = [];
    let failRestore = true;
    const f = await fixture((engine) => ({
      ...engine,
      write: (p, op, payload, meta) => {
        const req = payload as { txId?: string; archived?: boolean };
        if (op === "branchSet") writes.push(`${req.txId}:${req.archived}`);
        if (op === "branchSet" && req.archived === true) live.push(B);
        if (op === "branchSet" && req.archived === false && failRestore) {
          failRestore = false;
          return Effect.fail(toFinError(Object.assign(new Error("taken"), { code: "NAME_TAKEN" })));
        }
        return engine.write(p, op, payload, meta);
      },
    }));
    f.w.bindWriters(() => [...live]);
    await f.commitAs(A, "a1");
    const a = (await request(f, session(A, f.shared))).item;
    const first = await run(merge(f, a, "mr", { acceptPending: true }));
    // The answer says what the branch is: still archived, with a live co-writer on it.
    expect(first.archived).toBe(true);
    expect(await state(f, f.shared)).toBe("archived");
    // The same key again: the merge answers from its record; the archive in effect may be a
    // person's, so a retry never un-archives it.
    const again = await run(mergeReview(f.w, person, { itemId: a.id, expect: first.item.snapshot!, idemKey: "mr" }));
    expect(again.archived).toBe(true);
    expect(await state(f, f.shared)).toBe("archived");
    expect(writes.filter((w) => w.endsWith(":false"))).toEqual(["mr.unarchive:false"]);
  });
});

describe("archive retries (#307 final review)", () => {
  test("a same-key retry whose archive replays while a writer joins never un-archives", async () => {
    const live: string[] = [];
    const writes: string[] = [];
    let joinOnArchive = false;
    const f = await fixture((engine) => ({
      ...engine,
      write: (p, op, payload, meta) => {
        const req = payload as { txId?: string; archived?: boolean };
        if (op === "branchSet") writes.push(`${req.txId}:${req.archived}`);
        if (op === "branchSet" && req.archived === true && joinOnArchive) live.push(B);
        return engine.write(p, op, payload, meta);
      },
    }));
    f.w.bindWriters(() => [...live]);
    await f.commitAs(A, "a1");
    const a = (await request(f, session(A, f.shared))).item;
    const first = await run(merge(f, a, "mk", { acceptPending: true }));
    expect(first.archived).toBe(true);
    // A person restores the branch; on the retry a writer joins as its archive replays.
    await f.e.branchSet(JSON.stringify({ txId: "restore-1", author: "u", branch: f.shared, archived: false }));
    joinOnArchive = true;
    await run(mergeReview(f.w, person, { itemId: a.id, expect: first.item.snapshot!, idemKey: "mk" }));
    expect(writes.filter((w) => w.endsWith(":false"))).toEqual([]);
  });
});

describe("a decision whose final read cannot be planned (#307 review)", () => {
  test("a rejection on an evicted snapshot whose source keeps moving answers stale with no plan; a retry writes no second drop", async () => {
    let moves = 0;
    let n = 0;
    let drops = 0;
    const f = await fixture((engine, raw) => ({
      ...engine,
      plan: (p, from, into, include) =>
        include === undefined
          ? engine.plan(p, from, into)
          : Effect.flatMap(
              Effect.promise(async () => {
                if (moves-- > 0) await raw.commit(JSON.stringify({ txId: `moved-${++n}`, author: "ann", branch: from, baseRev: await raw.head(from), schemaVersion: SCHEMA_VERSION, ops: [asset(`moved-${n}`)] }));
              }),
              () => engine.plan(p, from, into, include),
            ),
      write: (p, op, payload, meta) => {
        // From the drop on, the source keeps moving.
        if (op === "dropMany") (drops++, (moves = Number.POSITIVE_INFINITY));
        return engine.write(p, op, payload, meta);
      },
    }));
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    const a = (await request(f, session(A, f.shared))).item;
    // The source moves once after the snapshot, and the snapshot's list is evicted (a restart).
    await f.commitAs("ann", "p1");
    const r = f.restarted();
    const snapshot = current(f, a).snapshot!;
    const reject = () => r.workflow.decide(person, { itemId: a.id, expect: snapshot, decisions: [{ txId: "a1", decision: "reject" }] });
    const view = await run(reject());
    expect(view.stale).toBe(true);
    expect(view.plan).toBeUndefined();
    expect(view.decisions.map((d) => [d.txId, d.decision])).toEqual([["a1", "reject"]]);
    expect((await plain(f)).a1).toBe("dropped");
    expect(drops).toBe(1);
    // The same decision again, the source still moving: nothing more is written.
    const head = await f.e.head("main");
    await Effect.runPromise(Effect.ignore(reject()));
    expect(await f.e.head("main")).toBe(head);
    expect(drops).toBe(1);
    // A read of the item answers it stale, with no plan, rather than failing.
    const read = await run(r.workflow.get(a.id));
    expect(read).toMatchObject({ stale: true });
    expect(read.plan).toBeUndefined();
  });
});

/** A branch `author` made of `from`, with one record of its author. */
async function branchOf(f: Fixture, name: string, author: string, from = f.shared): Promise<string> {
  const made = JSON.parse(await f.e.branchCreate(JSON.stringify({ txId: `b-${name}`, author, name, from }))) as { branchInfo: BranchView };
  await f.commitAs(author, `${name}-1`, undefined, made.branchInfo.id);
  return made.branchInfo.id;
}

/** An author-less item of `source` that `principal` asked for (as a session's request left it before reviews 0003). */
async function authorless(f: Fixture, principal: string, source = f.shared, rederived = false): Promise<ReviewItem> {
  const plan = await run(f.w.planner.now(P, source, "main"));
  return f.reviews.store.open({ projectId: P, kind: "branchReview", source, target: "main", snapshot: snapshotOf(plan, 1), title: "Before 0003", requestedBy: { principal }, rederived });
}

const requestChanges = (f: Fixture, item: ReviewItem) => run(decide(f, item, [], { requestChanges: {} }));

describe("reopen by the source's author (#353)", () => {
  test("the root's session reopens a person's and a re-derived author-less item; a try's request reopens a person's item", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    const a = session(A, f.shared);
    const whole = (await request(f, person)).item;
    await requestChanges(f, whole);
    expect((await refresh(f, whole, a)).item.state).toBe("open");
    await run(f.w.close(person, { itemId: whole.id, state: "dismissed" }));
    const derived = await authorless(f, "system:finisherd", f.shared, true);
    f.reviews.store.setState(derived.id, "changesRequested", principalKey(LOCAL));
    expect((await refresh(f, derived, a)).item.state).toBe("open");
    // A try the session made: its request of the try is author-less and hands the person's item back.
    const onTry = await branchOf(f, "try", A);
    const tried = (await request(f, person, onTry)).item;
    await requestChanges(f, tried);
    expect(await request(f, a, onTry)).toMatchObject({ existing: true, item: { id: tried.id, state: "open" } });
  });

  test("the parent reopens neither a co-writer's author item on its root nor a person's item on a child's root", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    const a = session(A, f.shared);
    // B's item on the root A made: only B (its author) or its requester hands it back.
    const b = (await request(f, session(B, f.shared))).item;
    await requestChanges(f, b);
    expect((await refresh(f, b, a)).item.state).toBe("changesRequested");
    expect((await request(f, a)).item.id).not.toBe(b.id);
    expect(current(f, b).state).toBe("changesRequested");
    // A child's root, made with the child's author: the parent is not its author.
    const C = "agent:fixer:01sessc000000000000000000c";
    const child = await branchOf(f, "child", C, "main");
    const theirs = (await request(f, person, child)).item;
    await requestChanges(f, theirs);
    expect((await refresh(f, theirs, a)).item.state).toBe("changesRequested");
    expect((await refresh(f, theirs, session(C, child))).item.state).toBe("open");
  });

  test("a person who made the branch reopens an item another asked for; the policy actor never reopens", async () => {
    const f = await fixture();
    const mine = await branchOf(f, "mine", principalKey(LOCAL), "main");
    // A session's request of a branch that is not its root: author-less, asked for by the session.
    const asked = (await request(f, session(B, f.shared), mine)).item;
    expect(asked).toMatchObject({ requestedBy: { principal: `agent:${SB}` } });
    await requestChanges(f, asked);
    expect((await refresh(f, asked, session(A, f.shared))).item.state).toBe("changesRequested");
    expect((await refresh(f, asked, person)).item.state).toBe("open");
    // A branch whose createdBy reads as the policy actor's: still not reopened by it.
    const auto = await branchOf(f, "auto", "policy:autoMerge", "main");
    const item = (await request(f, person, auto)).item;
    await requestChanges(f, item);
    const policy = policyCaller({ kind: "policy", policy: "autoMerge", enabledBy: "console:console" }, {} as WriteGuard, undefined);
    expect((await refresh(f, item, policy)).item.state).toBe("changesRequested");
  });
});

describe("adopting a pre-0003 author-less item (#354)", () => {
  test("the session's request adopts its own: same id, comments and decisions kept, reopened, an adopted event; a co-writer's accept stays out", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    const a = session(A, f.shared);
    const old = await authorless(f, principalKey(a.principal));
    await run(f.w.comment(person, { itemId: old.id, body: "looks fine" }));
    await run(decide(f, old, [["a1", "accept"], ["b1", "accept"]]));
    await requestChanges(f, old);
    const adopted = await request(f, a);
    expect(adopted).toMatchObject({ existing: true, item: { id: old.id, author: A, state: "open" } });
    expect(f.reviews.store.comments(old.id).map((c) => c.body)).toEqual(["looks fine"]);
    expect([...f.reviews.store.decisions(old.id).keys()]).toEqual(["a1", "b1"]);
    expect(f.reviews.store.events(old.id).filter((e) => e.kind === "refreshed").map((e) => e.details)).toContainEqual({ reason: "adopted" });
    expect(f.reviews.store.findOpen(P, "branchReview", f.shared, "main")).toBeUndefined();
    // Asked again: the same item, not adopted twice.
    expect((await request(f, a)).item.id).toBe(old.id);
    expect(f.reviews.store.events(old.id).filter((e) => (e.details as { reason?: unknown }).reason === "adopted")).toHaveLength(1);
    // The accept on B's record is recorded but outside A's scope: the merge brings A's alone.
    expect(listed((await get(f, adopted.item)).plan)).toEqual([
      ["a1", "willMerge"],
      ["b1", "excluded", "NOT_INCLUDED"],
    ]);
    expect((await run(merge(f, adopted.item, "ma"))).merge.merged).toEqual(["a1"]);
    expect(await plain(f)).toEqual({ a1: "alreadyPresent", b1: "willMerge" });
  });

  test("a plan that fails adopts nothing; a later request adopts at the heads then", async () => {
    let moves = 0;
    let n = 0;
    const f = await fixture((engine, raw) => ({
      ...engine,
      plan: (p, from, into, include) =>
        include === undefined
          ? engine.plan(p, from, into)
          : Effect.flatMap(
              Effect.promise(async () => {
                if (moves-- > 0) await raw.commit(JSON.stringify({ txId: `moved-${++n}`, author: "ann", branch: from, baseRev: await raw.head(from), schemaVersion: SCHEMA_VERSION, ops: [asset(`moved-${n}`)] }));
              }),
              () => engine.plan(p, from, into, include),
            ),
    }));
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    const a = session(A, f.shared);
    const old = await authorless(f, principalKey(a.principal));
    // Its whole-branch list is cached, as a read before the adoption leaves it.
    expect(listed((await get(f, old)).plan).map(([, s]) => s)).toEqual(["willMerge", "willMerge"]);
    moves = Number.POSITIVE_INFINITY;
    expect(await fail(f.w.request(a, { projectId: P, source: f.shared, title: "t" }))).toMatchObject({ code: "REVIEW_STALE", details: { reason: "replan" } });
    expect(current(f, old)).toMatchObject({ snapshot: old.snapshot });
    expect(current(f, old).author).toBeUndefined();
    expect(f.reviews.store.events(old.id).map((e) => e.kind)).toEqual(["opened"]);
    moves = 0;
    const adopted = (await request(f, a)).item;
    expect(adopted).toMatchObject({ id: old.id, author: A });
    expect(adopted.snapshot!.sourceSeq).toBe(await f.e.head(f.shared));
    const view = await get(f, adopted);
    expect(view.stale).toBe(false);
    expect(listed(view.plan).filter(([t]) => t === "a1" || t === "b1")).toEqual([
      ["a1", "willMerge"],
      ["b1", "excluded", "NOT_INCLUDED"],
    ]);
  });

  test("not adopted: a person's, a re-derived or another session's item, or one of a branch that is not the session's root", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    const a = session(A, f.shared);
    for (const by of [principalKey(LOCAL), "system:finisherd", principalKey(session(B, f.shared).principal)]) {
      const other = await authorless(f, by, f.shared, by === "system:finisherd");
      const mine = await request(f, a);
      expect(mine).toMatchObject({ existing: false, item: { author: A } });
      expect(current(f, other).author).toBeUndefined();
      expect(f.reviews.store.events(other.id).map((e) => e.kind)).toEqual(["opened"]);
      for (const i of [other, mine.item]) await run(f.w.close(person, { itemId: i.id, state: "dismissed" }));
    }
    // The session's own author-less request of its try stays author-less.
    const onTry = await branchOf(f, "try", A);
    const tried = await authorless(f, principalKey(a.principal), onTry);
    expect(await request(f, a, onTry)).toMatchObject({ existing: true, item: { id: tried.id } });
    expect(current(f, tried).author).toBeUndefined();
  });

  test("the author's open item wins: the request answers it and leaves the old one author-less", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    const a = session(A, f.shared);
    const mine = (await request(f, a)).item;
    const old = await authorless(f, principalKey(a.principal));
    expect(await request(f, a)).toMatchObject({ existing: true, item: { id: mine.id, author: A } });
    expect(current(f, old).author).toBeUndefined();
    // The store re-checks it: an author's open item answers it, the old one unchanged.
    expect(f.reviews.store.adopt(old.id, A, principalKey(a.principal), old.snapshot!)?.id).toBe(mine.id);
    expect(current(f, old).author).toBeUndefined();
  });

  test("store.adopt re-checks open, kind, author-less and requester in its transaction; sets the snapshot and reopens", async () => {
    const f = await fixture();
    await f.commitAs(A, "a1");
    const by = principalKey(session(A, f.shared).principal);
    const old = await authorless(f, by);
    const at = { ...old.snapshot!, plannedAt: 7 };
    expect(f.reviews.store.adopt(old.id, A, principalKey(LOCAL), at)).toBeUndefined();
    expect(f.reviews.store.adopt("01nosuchitem0000000000000x", A, by, at)).toBeUndefined();
    const conflict = f.reviews.store.open({ projectId: P, kind: "mergeConflict", source: f.shared, target: "main", title: "Conflicts", requestedBy: { principal: by } });
    expect(f.reviews.store.adopt(conflict.id, A, by, at)).toBeUndefined();
    f.reviews.store.setState(old.id, "dismissed", by);
    expect(f.reviews.store.adopt(old.id, A, by, at)).toBeUndefined();
    expect(current(f, old).author).toBeUndefined();
    const again = await authorless(f, by);
    f.reviews.store.setState(again.id, "changesRequested", principalKey(LOCAL));
    expect(f.reviews.store.adopt(again.id, A, by, at)).toMatchObject({ id: again.id, author: A, state: "open", snapshot: at });
    expect(f.reviews.store.events(again.id).map((e) => [e.kind, e.details])).toEqual([
      ["opened", {}],
      ["changesRequested", {}],
      ["reopened", {}],
      ["refreshed", { reason: "adopted" }],
    ]);
    expect(f.reviews.store.adopt(again.id, B, by, at)).toBeUndefined();
  });

  test("the plan cache keys by author: a list kept for an item while author-less is never its author's", () => {
    const cache = new PlanCache();
    const at = { sourceSeq: 1, targetSeq: 1, plannedAt: 1 };
    const plan = { sourceHead: { branch: "s", seq: 1 }, targetHead: { branch: "main", seq: 1 }, entries: [], conflicts: [], truncated: false } as unknown as ReviewPlan;
    cache.set({ id: "i" }, at, plan);
    expect(cache.get({ id: "i", author: A }, at)).toBeUndefined();
    expect(cache.get({ id: "i" }, at)).toBe(plan);
    cache.forget("i");
    expect(cache.size).toBe(0);
  });
});

/** A fixture whose plans wait at the gates `pause` queues: one gate per plan, in order. */
async function pausable(): Promise<{ f: Fixture; pause: () => { reached: Promise<void>; release: () => void } }> {
  const gates: Array<{ reached: () => void; release: Promise<void> }> = [];
  const f = await fixture((engine) => ({
    ...engine,
    plan: (p, from, into, include) =>
      Effect.flatMap(
        Effect.promise(async () => {
          const g = gates.shift();
          if (g !== undefined) (g.reached(), await g.release);
        }),
        () => engine.plan(p, from, into, include),
      ),
  }));
  const pause = () => {
    let reached!: () => void;
    let release!: () => void;
    const at = new Promise<void>((r) => (reached = r));
    gates.push({ reached, release: new Promise<void>((r) => (release = r)) });
    return { reached: at, release };
  };
  return { f, pause };
}

describe("adoption races (#354 review)", () => {
  /** A's and B's records, and A's session's author-less item from before 0003. */
  async function setup() {
    const { f, pause } = await pausable();
    await f.commitAs(A, "a1");
    await f.commitAs(B, "b1");
    const a = session(A, f.shared);
    const old = await authorless(f, principalKey(a.principal));
    return { f, pause, a, old };
  }

  test("a merge in flight holds the item: the request answers it unchanged and the merge keeps its whole-branch scope", async () => {
    const { f, pause, a, old } = await setup();
    await run(decide(f, old, [["a1", "accept"], ["b1", "accept"]]));
    const gate = pause();
    const merging = run(merge(f, old, "mw"));
    await gate.reached;
    expect(f.w.busy(old.id)).toBe(true);
    expect(await request(f, a)).toMatchObject({ existing: true, item: { id: old.id } });
    expect(current(f, old).author).toBeUndefined();
    gate.release();
    expect([...(await merging).merge.merged].sort()).toEqual(["a1", "b1"]);
    expect(f.w.busy(old.id)).toBe(false);
  });

  test("a rejection in flight holds the item: it drops what it read, the whole branch", async () => {
    const { f, pause, a, old } = await setup();
    const gate = pause();
    const closing = run(f.w.close(person, { itemId: old.id, state: "rejected" }));
    await gate.reached;
    expect((await request(f, a)).item).toMatchObject({ id: old.id });
    expect(current(f, old).author).toBeUndefined();
    gate.release();
    expect((await closing).item.state).toBe("rejected");
    expect(await plain(f)).toEqual({ a1: "dropped", b1: "dropped" });
  });

  test("a refresh in flight holds the item; adopted after it, the item never reads its whole-branch list", async () => {
    const { f, pause, a, old } = await setup();
    const gate = pause();
    const refreshing = refresh(f, old);
    await gate.reached;
    expect((await request(f, a)).item.author).toBeUndefined();
    gate.release();
    await refreshing;
    const adopted = await request(f, a);
    expect(adopted).toMatchObject({ existing: true, item: { id: old.id, author: A } });
    expect(listed((await get(f, adopted.item)).plan)).toEqual([
      ["a1", "willMerge"],
      ["b1", "excluded", "NOT_INCLUDED"],
    ]);
  });

  test("an operation that starts while the adoption is planned stops it at the write", async () => {
    const { f, pause, a, old } = await setup();
    const planned = pause();
    const adopting = run(f.w.request(a, { projectId: P, source: f.shared, title: "t" }));
    await planned.reached;
    const read = pause();
    const refreshing = refresh(f, old);
    await read.reached;
    planned.release();
    expect(await adopting).toMatchObject({ existing: true, item: { id: old.id } });
    expect(current(f, old).author).toBeUndefined();
    read.release();
    await refreshing;
  });

  test("a merge or rejection whose item was adopted under it is REVIEW_STALE {replan} and writes nothing", async () => {
    const { f, pause, a, old } = await setup();
    await run(decide(f, old, [["a1", "accept"], ["b1", "accept"]]));
    const by = principalKey(a.principal);
    const gate = pause();
    const merging = fail(merge(f, old, "mw"));
    await gate.reached;
    // Behind the workflow's back (its hold would refuse it).
    f.reviews.store.adopt(old.id, A, by, current(f, old).snapshot!);
    gate.release();
    expect(await merging).toMatchObject({ code: "REVIEW_STALE", details: { reason: "replan", itemId: old.id } });
    const other = await authorless(f, by);
    const again = pause();
    const closing = fail(f.w.close(person, { itemId: other.id, state: "rejected" }));
    await again.reached;
    f.reviews.store.adopt(other.id, B, by, current(f, other).snapshot!);
    again.release();
    expect(await closing).toMatchObject({ code: "REVIEW_STALE", details: { reason: "replan", itemId: other.id } });
    expect(await plain(f)).toEqual({ a1: "willMerge", b1: "willMerge" });
  });

  test("two overlapping requests: the second answers the first's item, existing", async () => {
    const { f, pause } = await pausable();
    await f.commitAs(A, "a1");
    const a = session(A, f.shared);
    const g1 = pause();
    const g2 = pause();
    const first = run(f.w.request(a, { projectId: P, source: f.shared, title: "t" }));
    // The gates go to the plans in the order they are reached, so the second request starts
    // once the first holds `g1` (#380: started together, either could reach its plan first).
    await g1.reached;
    const second = run(f.w.request(a, { projectId: P, source: f.shared, title: "t" }));
    await g2.reached;
    g1.release();
    const made = await first;
    expect(made).toMatchObject({ existing: false, item: { author: A } });
    g2.release();
    expect(await second).toMatchObject({ existing: true, item: { id: made.item.id } });
  });

  test("an item adopted between a request's lookup and its hold is looked up again, never planned whole", async () => {
    const { f, a, old } = await setup();
    const by = principalKey(a.principal);
    const findOpen = f.reviews.store.findOpen.bind(f.reviews.store);
    let once = true;
    // The adoption lands right after the person's lookup, where the fiber may yield.
    f.reviews.store.findOpen = (...args) => {
      const found = findOpen(...args);
      if (once && found?.id === old.id) (once = false, f.reviews.store.adopt(old.id, A, by, current(f, old).snapshot!));
      return found;
    };
    const mine = await request(f, person);
    expect(mine).toMatchObject({ existing: false });
    expect(mine.item.id).not.toBe(old.id);
    expect(mine.item.author).toBeUndefined();
    expect(current(f, old)).toMatchObject({ author: A, snapshot: old.snapshot });
  });
});

describe("re-derivation's re-check (#356)", () => {
  /** A fixture whose next plan runs `during` before it answers. */
  async function planning(): Promise<{ f: Fixture; during: (go: () => void) => void }> {
    let next: (() => void) | undefined;
    const f = await fixture((engine) => ({
      ...engine,
      plan: (p, from, into, include) =>
        Effect.map(engine.plan(p, from, into, include), (plan) => {
          const go = next;
          next = undefined;
          go?.();
          return plan;
        }),
    }));
    return { f, during: (go) => void (next = go) };
  }
  const snapshot = { sourceSeq: 1, targetSeq: 1, plannedAt: 1 };

  test("an author item opened while the branch is planned covers it: nothing is made", async () => {
    const { f, during } = await planning();
    await f.commitAs(A, "a1");
    during(() => void f.reviews.store.open({ projectId: P, kind: "branchReview", source: f.shared, target: "main", snapshot, title: "Mine", requestedBy: { principal: `agent:${SA}` }, author: A }));
    expect(await run(rederive(f.w, P))).toEqual([]);
    expect(f.reviews.store.list(P, { kind: "branchReview" }).map((i) => [i.author, i.rederived])).toEqual([[A, false]]);
  });

  test("an author-less item opened while the branch is planned is neither doubled nor reported made", async () => {
    const { f, during } = await planning();
    await f.commitAs(A, "a1");
    during(() => void f.reviews.store.open({ projectId: P, kind: "branchReview", source: f.shared, target: "main", snapshot, title: "Look", requestedBy: { principal: principalKey(LOCAL) } }));
    expect(await run(rederive(f.w, P))).toEqual([]);
    expect(f.reviews.store.list(P, { kind: "branchReview" }).map((i) => [i.author, i.rederived])).toEqual([[undefined, false]]);
    // With nothing opened meanwhile it is made, once (below).
  });

  test("a branch whose item was adopted while an earlier branch was planned is checked live, not skipped", async () => {
    let onPlan: ((from: string) => void) | undefined;
    const f = await fixture((engine) => ({
      ...engine,
      plan: (p, from, into, include) =>
        Effect.map(engine.plan(p, from, into, include), (plan) => {
          onPlan?.(from);
          return plan;
        }),
    }));
    const x = await branchOf(f, "x", A);
    const y = await branchOf(f, "y", A);
    await f.commitAs(B, "y-b", undefined, y);
    const by = `agent:${SA}`;
    const yPlan = await run(f.w.planner.now(P, y, f.shared));
    const legacy = f.reviews.store.open({ projectId: P, kind: "branchReview", source: y, target: f.shared, snapshot: snapshotOf(yPlan, 1), title: "Before 0003", requestedBy: { principal: by } });
    onPlan = (from) => {
      if (from !== x) return;
      onPlan = undefined;
      f.reviews.store.adopt(legacy.id, A, by, legacy.snapshot!);
    };
    const made = await run(rederive(f.w, P));
    const ofY = f.reviews.store.list(P, { kind: "branchReview" }).filter((i) => i.source === y && i.author === undefined);
    expect(ofY).toHaveLength(1);
    expect(ofY[0]).toMatchObject({ rederived: true });
    expect(made).toContain(ofY[0]!.id);
  });

  test("an author-less item is made once when nothing is opened meanwhile", async () => {
    const g = (await planning()).f;
    await g.commitAs(A, "a1");
    expect(await run(rederive(g.w, P))).toHaveLength(1);
    expect(await run(rederive(g.w, P))).toEqual([]);
  });
});
