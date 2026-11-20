// A review's drops in several records (#355 round 2; control-plane spec §8.2): `writeDrops` writes
// at most `DROP_RECORD_MAX` ids per `drop` record, each its own store transaction pinned to the
// same fresh source generation. When a later record is refused (here `HISTORY_REWOUND`), the
// earlier ones stay, and the review records them as its own (one event with their `dropTxs`), so
// a retried decision or rejection and a later `pending` treat them as the review's. And each write
// pins the fresh plan's generation, never the cached list's. On a fake engine port.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, ReviewItem } from "@finisher/contracts";
import type { BranchView, CommittedTx, Generation, ReviewEntry, ReviewPlan } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { mergeReview } from "../src/reviews/merge.ts";
import type { ReviewEngine } from "../src/reviews/plan.ts";
import { ReviewStore } from "../src/reviews/store.ts";
import { callerOf, DROP_RECORD_MAX, ReviewWorkflow } from "../src/reviews/workflow.ts";

let tmp: string;
const controls: ControlStore[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-review-chunks-"));
});

afterEach(async () => {
  await Promise.all(controls.splice(0).map((c) => c.close().catch(() => undefined)));
  rmSync(tmp, { recursive: true, force: true });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = (e: Effect.Effect<unknown, FinError>) => Effect.runPromise(Effect.flip(e));
const caller = callerOf(LOCAL, { actor: { kind: "user" }, guard: { denyBranches: [] } }, "pipe");
const rewind = finError("HISTORY_REWOUND", "branch \"s\" was rewound", { branch: "s", rev: 1, reason: "REWOUND" });

interface Write {
  readonly op: string;
  readonly payload: { drops?: string[]; undrops?: string[]; sourceGeneration?: Generation; txId: string };
  /** How many plans had been made when it was sent (the newest plan's generation `n`). */
  readonly plans: number;
}

/**
 * An open item over `n` origins `o0`.. of source `s` into `main`. Plan `k` (from 1) reports the
 * source generation `{incarnation: "inc", n: k}` and the origins dropped so far; a drop write is
 * applied unless `refuse(i)` (the i-th drop write, from 0) answers an error.
 */
function setup(n: number, refuse: (i: number) => FinError | undefined = () => undefined) {
  mkdirSync(join(tmp, "control"), { recursive: true, mode: 0o700 });
  const control = openControlStore(join(tmp, "control"), { serverId: "sid-1", checkpoint: false });
  controls.push(control);
  const store = new ReviewStore(control);
  const dropped = new Set<string>();
  const records: CommittedTx[] = [];
  const writes: Write[] = [];
  let plans = 0;
  let dropWrites = 0;
  const entry = (i: number): ReviewEntry => ({
    origin: `o${i}`,
    txId: `o${i}`,
    branch: "s",
    seq: i + 1,
    kind: "edit",
    author: "a",
    opsCount: 1,
    committedAt: 0,
    status: dropped.has(`o${i}`) ? "dropped" : "willMerge",
  });
  const engine: ReviewEngine = {
    resolveBranch: (_, r) => Effect.succeed(r),
    branches: () => Effect.succeed([{ id: "s", head: n } as BranchView, { id: "main", head: 2 } as BranchView]),
    plan: () =>
      Effect.sync((): ReviewPlan => {
        plans++;
        return {
          source: { branch: "s", seq: n, hash: "h", generation: { incarnation: "inc", n: plans } },
          target: { branch: "main", seq: 2, hash: "t", generation: { incarnation: "inc", n: 0 } },
          entries: Array.from({ length: n }, (_, i) => entry(i)),
          conflicts: [],
          truncated: false,
        };
      }),
    drops: () => Effect.sync(() => [...records]),
    write: (_, op, raw) => {
      const { projectId: _p, ...payload } = raw as Write["payload"] & { projectId: string };
      writes.push({ op, payload, plans });
      if (op === "merge") return Effect.succeed({ mergeId: payload.txId, committed: [], merged: [], skipped: [], excluded: [], sourceState: "active", dryRun: false, origins: [], placements: [] });
      const refused = refuse(dropWrites++);
      if (refused !== undefined) return Effect.fail(refused);
      for (const o of payload.drops ?? []) dropped.add(o);
      for (const o of payload.undrops ?? []) dropped.delete(o);
      const link = { kind: "drop", from: "s", ...(payload.drops === undefined ? {} : { drops: payload.drops }), ...(payload.undrops === undefined ? {} : { undrops: payload.undrops }) };
      const record = { rev: 3 + records.length, tx: { txId: payload.txId, author: "local:local", branch: "main" }, link, bindings: {} } as unknown as CommittedTx;
      records.push(record);
      return Effect.succeed(record);
    },
  };
  const w = new ReviewWorkflow({ store, engine });
  const snapshot = { sourceSeq: n, sourceHash: "h", targetSeq: 2, targetHash: "t", plannedAt: 0 };
  const item = store.open({ projectId: "p", kind: "branchReview", source: "s", target: "main", snapshot, title: "t", requestedBy: { principal: "local:local" } });
  const origins = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => `o${from + i}`);
  const decide = (txIds: ReadonlyArray<string>, decision: "accept" | "reject" | "pending") =>
    w.decide(caller, { itemId: item.id, expect: snapshot, decisions: txIds.map((txId) => ({ txId, decision })) });
  /** The `dropTxs` of each item event that carries them. */
  const ownDropEvents = () => store.events(item.id).flatMap((e) => ((e.details as { dropTxs?: string[] }).dropTxs === undefined ? [] : [(e.details as { dropTxs: string[] }).dropTxs]));
  return { w, item, store, writes, records, origins, decide, ownDropEvents, snapshot };
}

const stale = (item: ReviewItem) => ({ code: "REVIEW_STALE", details: { itemId: item.id, reason: "rewound" } });
const drops = (s: { writes: Write[] }) => s.writes.filter((x) => x.op === "drop");

describe("a review's drops in several records (#355 round 2)", () => {
  test("decide: the second record refused keeps the first as the review's own; no decision is stored; a pending then lifts it", async () => {
    const n = DROP_RECORD_MAX + 1;
    const s = setup(n, (i) => (i === 1 ? rewind : undefined));
    expect(await fail(s.decide(s.origins(0, n), "reject"))).toMatchObject(stale(s.item));
    const sent = drops(s);
    expect(sent.map((x) => x.payload.drops?.length)).toEqual([DROP_RECORD_MAX, 1]);
    expect(sent[1]!.payload.sourceGeneration).toEqual(sent[0]!.payload.sourceGeneration);
    expect(s.store.decisions(s.item.id).size).toBe(0);
    expect(s.store.get(s.item.id)?.state).toBe("open");
    expect(s.ownDropEvents()).toEqual([[s.records[0]!.tx.txId]]);
    // The first record's origin, set pending: the review's own drop, so it is lifted.
    await run(s.decide(["o0"], "pending"));
    expect(drops(s)[2]!.payload).toMatchObject({ undrops: ["o0"] });
    expect(drops(s)[2]!.payload.drops).toBeUndefined();
  });

  test("close {rejected}: the second record refused keeps the item open with the first recorded; a retry drops only what is left", async () => {
    const n = DROP_RECORD_MAX + 1;
    const s = setup(n, (i) => (i === 1 ? rewind : undefined));
    expect(await fail(s.w.close(caller, { itemId: s.item.id, state: "rejected" }))).toMatchObject(stale(s.item));
    expect(s.store.get(s.item.id)?.state).toBe("open");
    expect(s.ownDropEvents()).toEqual([[s.records[0]!.tx.txId]]);
    const closed = await run(s.w.close(caller, { itemId: s.item.id, state: "rejected" }));
    expect(closed.item.state).toBe("rejected");
    expect(drops(s)[2]!.payload.drops).toEqual([`o${DROP_RECORD_MAX}`]);
  });

  test("the first record refused: nothing is recorded", async () => {
    const s = setup(DROP_RECORD_MAX + 1, (i) => (i === 0 ? rewind : undefined));
    expect(await fail(s.w.close(caller, { itemId: s.item.id, state: "rejected" }))).toMatchObject(stale(s.item));
    expect(drops(s)).toHaveLength(1);
    expect(s.ownDropEvents()).toEqual([]);
    expect(s.store.get(s.item.id)?.state).toBe("open");
  });

  test("exactly DROP_RECORD_MAX ids: one record", async () => {
    const s = setup(DROP_RECORD_MAX);
    await run(s.w.close(caller, { itemId: s.item.id, state: "rejected" }));
    expect(drops(s).map((x) => x.payload.drops?.length)).toEqual([DROP_RECORD_MAX]);
  });
});

describe("the generation pinned is the fresh plan's, not the cached list's (#355 review)", () => {
  /** Each write pins the newest plan's generation, never the cached one (plan 1). */
  const pinnedFresh = (writes: ReadonlyArray<Write>) => {
    for (const x of writes) {
      expect(x.payload.sourceGeneration).toEqual({ incarnation: "inc", n: x.plans });
      expect(x.plans).toBeGreaterThan(1);
    }
  };

  test("decide and merge", async () => {
    const s = setup(2);
    // The cached list: plan 1.
    await run(s.w.planner.atSnapshot(s.store.get(s.item.id)!));
    await run(s.decide(["o0"], "reject"));
    await run(s.decide(["o1"], "accept"));
    await run(mergeReview(s.w, caller, { itemId: s.item.id, expect: s.store.get(s.item.id)!.snapshot!, idemKey: "m1" }));
    expect(s.writes.map((x) => x.op)).toEqual(["drop", "merge"]);
    pinnedFresh(s.writes);
  });

  test("close {rejected}", async () => {
    const c = setup(2);
    await run(c.w.planner.atSnapshot(c.store.get(c.item.id)!));
    await run(c.w.close(caller, { itemId: c.item.id, state: "rejected" }));
    expect(c.writes.map((x) => x.op)).toEqual(["drop"]);
    pinnedFresh(c.writes);
  });
});
