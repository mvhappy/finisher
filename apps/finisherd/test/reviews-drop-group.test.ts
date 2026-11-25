// A review's drops in one store transaction (#375; control-plane spec §8.2): `writeDrops` sends
// one `dropMany` call, which the store cuts into `drop` records of at most 4,096 ids
// (`<groupId>-<n>`) and writes all or none. A rejection or decision over more than 4,096 origins
// records every record as the review's own (`dropTxs`); a refusal leaves no drop, no decision, no
// audit row and no event; an accept's cancellations are audited once the group commits; the
// snapshot moves over a group of several records; and a `partialDrops` event #355 stored still
// counts as the review's own. Each write pins the fresh plan's generation, never the cached
// list's. On a fake engine port that cuts groups as the store does.
import { chmodSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, ReviewItem } from "@finisher/contracts";
import type { BranchView, CommittedTx, Generation, ReviewEntry, ReviewPlan } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { Audit, type AuditInput } from "../src/control/audit.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { mergeReview } from "../src/reviews/merge.ts";
import type { ReviewEngine } from "../src/reviews/plan.ts";
import { ReviewStore } from "../src/reviews/store.ts";
import { dropIndex, isReviewsOwn, reviewDrops } from "../src/reviews/undrop.ts";
import { callerOf, ReviewWorkflow } from "../src/reviews/workflow.ts";

/** fin-core's `MAX_DROP_IDS`: the ids of one `drop` record of a group. */
const RECORD_MAX = 4096;

let tmp: string;
const controls: ControlStore[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-review-group-"));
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
  readonly payload: { drops?: string[]; undrops?: string[]; sourceGeneration?: Generation; txId: string; argsHash?: string };
  /** How many plans had been made when it was sent (the newest plan's generation `n`). */
  readonly plans: number;
}

/** A project id as the audit log's schema takes one. */
const PROJECT = "01jc0000000000000000000prj";

/** Another principal, whose drop record `bob-1` holds the first `othersDropped` origins at the start. */
const BOB = "agent:01jc0000000000000000000bob";

interface AuditRow {
  readonly kind: string;
  readonly details: { readonly count: number; readonly records?: number; readonly txId?: string; readonly dropTx?: string; readonly droppedBy?: string };
}

/**
 * An open item over `n` origins `o0`.. of source `s` into `main`. Plan `k` (from 1) reports the
 * source generation `{incarnation: "inc", n: k}`, the origins dropped so far and the target's
 * head (2 plus the drop records on it); a `dropMany` write is cut into records of `RECORD_MAX`
 * ids at the target's next revs unless `refuse(i)` (the i-th group, from 0) answers an error.
 * `othersDropped` origins start dropped by `BOB`; audit rows are collected.
 */
function setup(n: number, refuse: (i: number) => FinError | undefined = () => undefined, othersDropped = 0) {
  // A control store of its own: a test may set up twice.
  const dir = mkdtempSync(join(tmp, "control-"));
  chmodSync(dir, 0o700);
  const control = openControlStore(dir, { serverId: "sid-1", checkpoint: false });
  controls.push(control);
  const store = new ReviewStore(control);
  const dropped = new Set<string>();
  const records: CommittedTx[] = [];
  const audited: AuditRow[] = [];
  const record = (txId: string, author: string, drops: string[], undrops: string[]) => {
    for (const o of drops) dropped.add(o);
    for (const o of undrops) dropped.delete(o);
    const link = { kind: "drop", from: "s", ...(drops.length === 0 ? {} : { drops }), ...(undrops.length === 0 ? {} : { undrops }) };
    const r = { rev: 3 + records.length, tx: { txId, author, branch: "main" }, link, bindings: {} } as unknown as CommittedTx;
    records.push(r);
    return r;
  };
  if (othersDropped > 0) record("bob-1", BOB, Array.from({ length: othersDropped }, (_, i) => `o${i}`), []);
  const writes: Write[] = [];
  let plans = 0;
  let groups = 0;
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
  const target = () => 2 + records.length;
  const engine: ReviewEngine = {
    resolveBranch: (_, r) => Effect.succeed(r),
    branches: () => Effect.sync(() => [{ id: "s", head: n } as BranchView, { id: "main", head: target() } as BranchView]),
    plan: () =>
      Effect.sync((): ReviewPlan => {
        plans++;
        return {
          sourceHead: { branch: "s", seq: n, hash: "h", branchGeneration: { incarnation: "inc", n: plans } },
          targetHead: { branch: "main", seq: target(), hash: "t", branchGeneration: { incarnation: "inc", n: 0 } },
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
      const refused = refuse(groups++);
      if (refused !== undefined) return Effect.fail(refused);
      // As the store cuts a group: sorted lists, drops then undrops, `RECORD_MAX` ids a record.
      const ids = [...[...(payload.drops ?? [])].sort().map((id) => ({ id, drop: true })), ...[...(payload.undrops ?? [])].sort().map((id) => ({ id, drop: false }))];
      const committed: CommittedTx[] = [];
      for (let i = 0; i < ids.length; i += RECORD_MAX) {
        const chunk = ids.slice(i, i + RECORD_MAX);
        const of = (drop: boolean) => chunk.filter((x) => x.drop === drop).map((x) => x.id);
        committed.push(record(`${payload.txId}-${committed.length + 1}`, "local:local", of(true), of(false)));
      }
      return Effect.succeed({ groupId: payload.txId, committed });
    },
  };
  // Each row is kept as sent and in a real audit log over the control store (its closed schema).
  const persisted = new Audit(control);
  const audit = {
    append: (row: AuditInput) => {
      audited.push(row as unknown as AuditRow);
      persisted.append(row);
    },
  };
  const w = new ReviewWorkflow({ store, engine, audit });
  const snapshot = { sourceSeq: n, sourceHash: "h", targetSeq: target(), targetHash: "t", plannedAt: 0 };
  const item = store.open({ projectId: PROJECT, kind: "branchReview", source: "s", target: "main", snapshot, title: "t", requestedBy: { principal: "local:local" } });
  const origins = (from: number, to: number) => Array.from({ length: to - from }, (_, i) => `o${from + i}`);
  const decide = (txIds: ReadonlyArray<string>, decision: "accept" | "reject" | "pending") =>
    w.decide(caller, { itemId: item.id, expect: store.get(item.id)!.snapshot!, decisions: txIds.map((txId) => ({ txId, decision })) });
  /** The `dropTxs` of each item event that carries them. */
  const ownDropEvents = () => store.events(item.id).flatMap((e) => ((e.details as { dropTxs?: string[] }).dropTxs === undefined ? [] : [(e.details as { dropTxs: string[] }).dropTxs]));
  /** The cancellation audit rows (one per drop of another an accept lifted), by origin. */
  const cancellations = () => audited.filter((a) => a.details.txId !== undefined).map((a) => [a.details.txId, a.details.dropTx, a.details.droppedBy]);
  /** The `history.drop` rows of the review's own writes: `[count, records]`. */
  const groupRows = () => audited.filter((a) => a.details.txId === undefined).map((a) => [a.details.count, a.details.records]);
  /** The persisted `history.drop` rows of the review's own writes, oldest first: their details. */
  const persistedRows = () =>
    persisted
      .list({ kind: "history.drop" })
      .entries.filter((e) => e.details.txId === undefined)
      .map((e) => e.details)
      .reverse();
  return { w, item, store, writes, records, origins, decide, ownDropEvents, snapshot, audited, cancellations, groupRows, record, persistedRows };
}

const stale = (item: ReviewItem) => ({ code: "REVIEW_STALE", details: { itemId: item.id, reason: "rewound" } });
const groups = (s: { writes: Write[] }) => s.writes.filter((x) => x.op !== "merge");
const txIds = (rs: ReadonlyArray<CommittedTx>) => rs.map((r) => r.tx.txId);

describe("a review's drops in one store transaction (#375)", () => {
  test("decide: more than 4,096 rejections are one group; every record is the review's own", async () => {
    const n = RECORD_MAX + 1;
    const s = setup(n);
    await run(s.decide(s.origins(0, n), "reject"));
    const sent = groups(s);
    expect(sent.map((x) => [x.op, x.payload.drops?.length, x.payload.undrops])).toEqual([["dropMany", n, undefined]]);
    // The argsHash covers the whole request (`dropPayload`).
    expect(sent[0]!.payload.argsHash).toMatch(/^blake3:[0-9a-f]{64}$/);
    const group = sent[0]!.payload.txId;
    expect(group).toMatch(/^review-[0-9A-Za-z]+$/);
    expect(txIds(s.records)).toEqual([`${group}-1`, `${group}-2`]);
    expect(s.ownDropEvents()).toEqual([[`${group}-1`, `${group}-2`]]);
    expect(s.store.decisions(s.item.id).size).toBe(n);
    expect(s.groupRows()).toEqual([[n, 2]]);
    expect(s.persistedRows()).toEqual([{ projectId: PROJECT, item: s.item.id, count: n, records: 2, transport: "pipe" }]);
  });

  test("close {rejected}: one group of every open origin; the item closes", async () => {
    const n = RECORD_MAX + 1;
    const s = setup(n);
    const closed = await run(s.w.close(caller, { itemId: s.item.id, state: "rejected" }));
    expect(closed.item.state).toBe("rejected");
    expect(groups(s).map((x) => x.payload.drops?.length)).toEqual([n]);
    expect(s.records).toHaveLength(2);
    expect(s.groupRows()).toEqual([[n, 2]]);
    expect(s.persistedRows()).toEqual([{ projectId: PROJECT, item: s.item.id, count: n, records: 2, transport: "pipe" }]);
    // The closed event names both records, so they count as the review's own.
    const own = txIds(s.records);
    expect(s.store.events(s.item.id).find((e) => e.kind === "closed")?.details).toEqual({ state: "rejected", dropTxs: own });
    expect([...reviewDrops(s.w, s.item.id)].sort()).toEqual(own);
    const index = await run(dropIndex(s.w, s.item));
    for (const o of ["o0", `o${RECORD_MAX}`]) expect(isReviewsOwn(index, reviewDrops(s.w, s.item.id), o)).toBe(true);
  });

  test("a refusal leaves no drop, no decision, no audit row and no event; the retry writes the whole group", async () => {
    const n = RECORD_MAX + 1;
    const s = setup(n, (i) => (i === 0 ? rewind : undefined));
    const events = s.store.events(s.item.id).length;
    expect(await fail(s.decide(s.origins(0, n), "reject"))).toMatchObject(stale(s.item));
    expect(s.records).toEqual([]);
    expect(s.store.decisions(s.item.id).size).toBe(0);
    expect(s.audited).toEqual([]);
    expect(s.store.events(s.item.id)).toHaveLength(events);
    expect(s.store.get(s.item.id)?.state).toBe("open");
    // Nothing was written: the retry drops every origin again.
    await run(s.decide(s.origins(0, n), "reject"));
    expect(groups(s).map((x) => x.payload.drops?.length)).toEqual([n, n]);
    expect(s.records).toHaveLength(2);
  });

  test("close {rejected} refused: the item stays open and nothing is written", async () => {
    const s = setup(RECORD_MAX + 1, (i) => (i === 0 ? rewind : undefined));
    expect(await fail(s.w.close(caller, { itemId: s.item.id, state: "rejected" }))).toMatchObject(stale(s.item));
    expect(s.store.get(s.item.id)?.state).toBe("open");
    expect(s.records).toEqual([]);
    expect(s.audited).toEqual([]);
    expect(s.store.events(s.item.id).filter((e) => (e.details as { reason?: string }).reason === "partialDrops")).toEqual([]);
  });

  test("accepts lifting another's drops: the cancellations are audited once the group commits, none when it is refused", async () => {
    const n = RECORD_MAX + 1;
    const refused = setup(n, (i) => (i === 0 ? rewind : undefined), n);
    expect(await fail(refused.decide(refused.origins(0, n), "accept"))).toMatchObject(stale(refused.item));
    expect(refused.audited).toEqual([]);

    const s = setup(n, undefined, n);
    const view = await run(s.decide(s.origins(0, n), "accept"));
    expect(groups(s).map((x) => [x.payload.drops, x.payload.undrops?.length])).toEqual([[undefined, n]]);
    expect(view.undropped).toHaveLength(n);
    expect(s.cancellations()).toEqual(s.origins(0, n).map((o) => [o, "bob-1", BOB]));
    expect(s.groupRows()).toEqual([[n, 2]]);
    // An undrop-only group is not the review's own drop.
    expect(s.ownDropEvents()).toEqual([]);
  });

  test("accepts lifting another's drops in one record: each cancellation audited once", async () => {
    const s = setup(2, undefined, 2);
    const view = await run(s.decide(["o0", "o1"], "accept"));
    expect(view.undropped).toEqual([
      { txId: "o0", dropTx: "bob-1", droppedBy: BOB },
      { txId: "o1", dropTx: "bob-1", droppedBy: BOB },
    ]);
    expect(s.cancellations()).toEqual([
      ["o0", "bob-1", BOB],
      ["o1", "bob-1", BOB],
    ]);
    expect(s.groupRows()).toEqual([[2, 1]]);
  });

  test("the snapshot moves over a group of several records", async () => {
    const n = RECORD_MAX + 1;
    const s = setup(n);
    const before = s.store.get(s.item.id)!.snapshot!;
    await run(s.decide(s.origins(0, n), "reject"));
    const after = s.store.get(s.item.id)!.snapshot!;
    expect(s.records.map((r) => r.rev)).toEqual([before.targetSeq + 1, before.targetSeq + 2]);
    expect(after.targetSeq).toBe(before.targetSeq + 2);
    expect(after.sourceSeq).toBe(before.sourceSeq);
  });

  test("a partialDrops event #355 stored still counts as the review's own: a pending lifts its drop", async () => {
    const s = setup(3);
    // A record of a chunked rejection whose later record was refused, recorded as #355 did.
    s.record("review-old-1", "local:local", ["o0"], []);
    s.store.setDecisions(s.item.id, [], "local:local", { dropTxs: ["review-old-1"], reason: "partialDrops" });
    await run(s.decide(["o0"], "pending"));
    const sent = groups(s);
    expect(sent.map((x) => [x.payload.drops, x.payload.undrops])).toEqual([[undefined, ["o0"]]]);
    // Without that event the drop would be another's: a pending leaves it.
    const t = setup(3);
    t.record("review-old-1", "local:local", ["o0"], []);
    await run(t.decide(["o0"], "pending"));
    expect(groups(t)).toEqual([]);
  });

  test("exactly 4,096 ids: a group of one record", async () => {
    const s = setup(RECORD_MAX);
    await run(s.w.close(caller, { itemId: s.item.id, state: "rejected" }));
    expect(groups(s).map((x) => x.payload.drops?.length)).toEqual([RECORD_MAX]);
    expect(txIds(s.records)).toEqual([`${groups(s)[0]!.payload.txId}-1`]);
    expect(s.groupRows()).toEqual([[RECORD_MAX, 1]]);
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
    expect(s.writes.map((x) => x.op)).toEqual(["dropMany", "merge"]);
    pinnedFresh(s.writes);
  });

  test("close {rejected}", async () => {
    const c = setup(2);
    await run(c.w.planner.atSnapshot(c.store.get(c.item.id)!));
    await run(c.w.close(caller, { itemId: c.item.id, state: "rejected" }));
    expect(c.writes.map((x) => x.op)).toEqual(["dropMany"]);
    pinnedFresh(c.writes);
  });
});
