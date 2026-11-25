// A rewind between a review's fresh plan and the store's write (#355; control-plane spec §8.2,
// §8.4): `review.merge`, `review.close {rejected}` and a decision's drops pin the fresh plan's
// source generation (`sourceGeneration`), so fin-store refuses the write with `HISTORY_REWOUND`,
// which the workflow answers as `REVIEW_STALE {reason: rewound}`: nothing is written, the item
// stays open, and no conflict item is observed. The same-`mergeId` retry sends no generation.
// Against a real fin-node engine and `control.db`; the rewind is injected in the engine port
// between `Planner.standing` and the write, as a generation the store no longer holds (another
// database's), so the real store answers the refusal.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, ReviewItem } from "@finisher/contracts";
import { type BranchView, type CommittedTx, type Generation, type ReviewPlan, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { toFinError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { mergeReview } from "../src/reviews/merge.ts";
import type { ReviewEngine } from "../src/reviews/plan.ts";
import { makeReviews, type Reviews } from "../src/reviews/service.ts";
import { callerOf } from "../src/reviews/workflow.ts";
import { addAsset } from "./support/ndjson-client.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";

let tmp: string;
const engines: Engine[] = [];
const controls: ControlStore[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-review-rewound-"));
});

afterEach(async () => {
  await Promise.all(engines.splice(0).map((e) => e.close().catch(() => undefined)));
  await Promise.all(controls.splice(0).map((c) => c.close().catch(() => undefined)));
  rmSync(tmp, { recursive: true, force: true });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = (e: Effect.Effect<unknown, FinError>) => Effect.runPromise(Effect.flip(e));
const json = <A>(f: () => Promise<string>): Effect.Effect<A, FinError> => Effect.tryPromise({ try: async () => JSON.parse(await f()) as A, catch: toFinError });

const person = callerOf(LOCAL, { actor: { kind: "user" } }, "socket");
/** An `asset.add` of its own file below the project folder, with a made-up `fp2` fingerprint named by `txId` (arch D40). */
const asset = (txId: string) => ({ ...addAsset(`$${txId}`, `media/${txId}.mov`), fingerprint: `fp2:${Buffer.from(txId).toString("hex").padEnd(64, "0").slice(0, 64)}` });

interface Fixture {
  readonly e: Engine;
  readonly reviews: Reviews;
  readonly side: string;
  /** Every `merge` and `drop` payload the workflow sent, in order. */
  readonly sent: Array<{ op: string; payload: Record<string, unknown> }>;
  /** While `rewind` is set, a pinned merge or drop reaches the store as if the source was rewound since. */
  readonly inject: { rewind: boolean };
}

/**
 * A project whose `main` holds an asset and whose `side` branch holds `s1` and `s2`, a person's
 * review of it open. The engine port forwards to fin-node; with `rewind` set, the generation a
 * merge or drop pins is one the store no longer holds.
 */
async function fixture(): Promise<Fixture> {
  const root = mkdtempSync(join(tmp, "fx-"));
  mkdirSync(join(root, "sd"));
  mkdirSync(join(root, "control"));
  const e = await Engine.create(join(root, "sd"), join(root, "p"), "Demo", "30");
  engines.push(e);
  await e.commit(JSON.stringify({ txId: "m0", author: "u", branch: "main", baseRev: 0, schemaVersion: SCHEMA_VERSION, ops: [addAsset()] }));
  const side = (JSON.parse(await e.branchCreate(JSON.stringify({ txId: "b-side", author: "u", name: "side", from: "main" }))) as { branchInfo: BranchView }).branchInfo.id;
  for (const txId of ["s1", "s2"]) await e.commit(JSON.stringify({ txId, author: "u", branch: side, baseRev: await e.head(side), schemaVersion: SCHEMA_VERSION, ops: [asset(txId)] }));
  const control = openControlStore(join(root, "control"), { serverId: "sid-1", checkpoint: false });
  controls.push(control);
  const sent: Fixture["sent"] = [];
  const inject = { rewind: false };
  const engine: ReviewEngine = {
    drops: (_p, branch) => Effect.map(json<CommittedTx[]>(() => e.opsSince(branch, 0)), (rs) => rs.filter((r) => r.link?.kind === "drop")),
    resolveBranch: (_p, ref) => json(() => e.resolveBranch(ref)),
    branches: () => json<BranchView[]>(() => e.branches(true)),
    plan: (_p, from, into, include) => json(() => e.reviewPlan(JSON.stringify({ from, into, ...(include === undefined ? {} : { include }) }))),
    write: (_p, op, payload, meta) => {
      const { projectId: _projectId, ...req } = payload as Record<string, unknown>;
      if (op === "merge" || op === "dropMany") sent.push({ op, payload: req });
      const pinned = req.sourceGeneration as Generation | undefined;
      const out = inject.rewind && pinned !== undefined ? { ...req, sourceGeneration: { ...pinned, incarnation: "01rebuiltrebuiltrebuiltreb" } } : req;
      return json(() => e[op](JSON.stringify(out), JSON.stringify(meta)));
    },
  };
  return { e, reviews: makeReviews(control, { engine }), side, sent, inject };
}

const open = async (f: Fixture) => (await run(f.reviews.workflow.request(person, { projectId: P, source: f.side, title: "Please look" }))).item;
const current = (f: Fixture, item: ReviewItem) => f.reviews.store.get(item.id)!;
const decide = (f: Fixture, item: ReviewItem, decision: "accept" | "reject") =>
  f.reviews.workflow.decide(person, { itemId: item.id, expect: current(f, item).snapshot!, decisions: ["s1", "s2"].map((txId) => ({ txId, decision })) });
const merge = (f: Fixture, item: ReviewItem, idemKey: string) => mergeReview(f.reviews.workflow, person, { itemId: item.id, expect: current(f, item).snapshot!, idemKey });
/** The source's generation now, as a fresh review plan reports it. */
const generation = async (f: Fixture) => (JSON.parse(await f.e.reviewPlan(JSON.stringify({ from: f.side, into: "main" }))) as ReviewPlan).sourceHead.branchGeneration;
const dropsOnMain = async (f: Fixture) => (JSON.parse(await f.e.opsSince("main", 0)) as CommittedTx[]).filter((r) => r.link?.kind === "drop").length;

const rewound = (item: ReviewItem) => ({
  code: "REVIEW_STALE",
  details: { itemId: item.id, reason: "rewound" },
  fix: "Refresh the review, check what it lists, then decide or merge again.",
});

describe("a rewind between the fresh plan and the store's write (#355)", () => {
  test("merge: REVIEW_STALE {rewound}, the item stays open with no mergeId, nothing is written and no conflict item opens; the retry sends no generation", async () => {
    const f = await fixture();
    const item = await open(f);
    await run(decide(f, item, "accept"));
    const head = await f.e.head("main");
    f.inject.rewind = true;
    expect(await fail(merge(f, item, "m1"))).toMatchObject(rewound(item));
    expect(f.sent.map((s) => [s.op, s.payload.sourceGeneration])).toEqual([["merge", await generation(f)]]);
    expect(await f.e.head("main")).toBe(head);
    expect(current(f, item)).toMatchObject({ state: "open" });
    expect(current(f, item).mergeId).toBeUndefined();
    expect(f.reviews.store.list(P, { kind: "mergeConflict" })).toEqual([]);

    // Not rewound: the real store takes the pinned generation and merges.
    f.inject.rewind = false;
    const merged = await run(merge(f, item, "m1"));
    expect([...merged.merge.merged].sort()).toEqual(["s1", "s2"]);
    expect(f.sent[1]!.payload.sourceGeneration).toEqual(await generation(f));
    expect(current(f, item)).toMatchObject({ state: "merged", mergeId: "m1" });

    // The same-mergeId retry pins nothing, so it answers from the log whatever happened since.
    f.inject.rewind = true;
    const again = await run(merge(f, item, "m1"));
    expect(again.merge.mergeId).toBe("m1");
    expect(f.sent).toHaveLength(3);
    expect(f.sent[2]!.payload).not.toHaveProperty("sourceGeneration");
  });

  test("close {rejected}: REVIEW_STALE {rewound}, the item stays open and nothing is dropped", async () => {
    const f = await fixture();
    const item = await open(f);
    f.inject.rewind = true;
    expect(await fail(f.reviews.workflow.close(person, { itemId: item.id, state: "rejected" }))).toMatchObject(rewound(item));
    expect(f.sent.map((s) => [s.op, s.payload.sourceGeneration])).toEqual([["dropMany", await generation(f)]]);
    expect(current(f, item).state).toBe("open");
    expect(await dropsOnMain(f)).toBe(0);
    f.inject.rewind = false;
    expect((await run(f.reviews.workflow.close(person, { itemId: item.id, state: "rejected" }))).item.state).toBe("rejected");
    expect(await dropsOnMain(f)).toBe(1);
  });

  test("a decision's rejections: REVIEW_STALE {rewound}, no drop and no decision stored", async () => {
    const f = await fixture();
    const item = await open(f);
    f.inject.rewind = true;
    expect(await fail(decide(f, item, "reject"))).toMatchObject(rewound(item));
    expect(f.sent.map((s) => s.payload.sourceGeneration)).toEqual([await generation(f)]);
    expect(await dropsOnMain(f)).toBe(0);
    expect(f.reviews.store.decisions(item.id).size).toBe(0);
    f.inject.rewind = false;
    await run(decide(f, item, "reject"));
    expect(await dropsOnMain(f)).toBe(1);
  });

  test("fin-node passes sourceGeneration to the store: a stale one is HISTORY_REWOUND, none is today's merge", async () => {
    const f = await fixture();
    const g = (await generation(f))!;
    expect(g).toMatchObject({ n: 0 });
    const req = (txId: string, sourceGeneration?: Generation) => JSON.stringify({ txId, author: "u", from: f.side, into: "main", ...(sourceGeneration === undefined ? {} : { sourceGeneration }) });
    const stale = await fail(json(() => f.e.merge(req("m1", { ...g, n: g.n + 1 }), JSON.stringify({ actor: { kind: "user" } }))));
    expect(stale).toMatchObject({ code: "HISTORY_REWOUND" });
    const dropped = await fail(json(() => f.e.drop(JSON.stringify({ txId: "d1", author: "u", from: f.side, into: "main", drops: ["s1"], sourceGeneration: { ...g, incarnation: "x" } }), JSON.stringify({ actor: { kind: "user" } }))));
    expect(dropped).toMatchObject({ code: "HISTORY_REWOUND", details: { reason: "REBUILT" } });
    const report = JSON.parse(await f.e.merge(req("m2"), JSON.stringify({ actor: { kind: "user" } }))) as { merged: string[] };
    expect(report.merged.sort()).toEqual(["s1", "s2"]);
  });
});
