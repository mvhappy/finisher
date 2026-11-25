// The archive sweep (#367; control-plane spec §8.2): the last writer's end rule for a root whose
// end check was skipped. At project load (`sweepArchives`, after re-derivation) and after a
// request released its mark (`Sweeps.afterRequest`); keyed `<newest merged itemId>.sweep.archive`,
// actor `{system}`; never with the writers unbound, a live (interrupted) writer, an open item or
// entries left; a protected root is one warning; a root a person restored after any archive this
// server made or observed is left alone (`sourceArchived`, reviews 0004); the protected list is
// read and the write made under the policy gate; at most `SWEEP_MAX` plans per load, newest merge
// first. Against a real fin-node engine and `control.db`, but for the bound, a fake engine.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, ReviewItem } from "@finisher/contracts";
import { type BranchView, type CommittedTx, type ReviewPlan, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError, toFinError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { mergeReview } from "../src/reviews/merge.ts";
import type { ReviewEngine } from "../src/reviews/plan.ts";
import { makeReviews, type Reviews, startReviews } from "../src/reviews/service.ts";
import { SWEEP_MAX, sweepArchives } from "../src/reviews/sweep.ts";
import { callerOf, type ReviewWorkflow } from "../src/reviews/workflow.ts";
import { addAsset } from "./support/ndjson-client.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const SA = "01sessa000000000000000000a";
const SB = "01sessb000000000000000000b";
const A = `agent:editor:${SA}`;
const B = `agent:fixer:${SB}`;
const SYSTEM = "system:finisherd";

let tmp: string;
const engines: Engine[] = [];
const controls: ControlStore[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-review-sweep-"));
});

afterEach(async () => {
  await Promise.all(engines.splice(0).map((e) => e.close().catch(() => undefined)));
  await Promise.all(controls.splice(0).map((c) => c.close().catch(() => undefined)));
  rmSync(tmp, { recursive: true, force: true });
});

const run = <X>(e: Effect.Effect<X, FinError>) => Effect.runPromise(e);
const fail = (e: Effect.Effect<unknown, FinError>) => Effect.runPromise(Effect.flip(e));
const json = <X>(f: () => Promise<string>): Effect.Effect<X, FinError> => Effect.tryPromise({ try: async () => JSON.parse(await f()) as X, catch: toFinError });
const tick = () => new Promise((r) => setTimeout(r, 20));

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

type Gate = () => Promise<"fail" | void>;
/** One-shot gates around the engine: each runs once, at the first call that reaches it. */
interface Gates {
  beforePlan?: Gate;
  afterPlan?: Gate;
  beforeArchive?: Gate;
  /** After an archive's `branchSet` committed, inside the archive's hold. */
  afterArchive?: Gate;
  /** After a branch list was read (its answer already made). */
  afterBranches?: Gate;
}

interface Fixture {
  readonly e: Engine;
  readonly control: ControlStore;
  readonly reviews: Reviews;
  readonly w: ReviewWorkflow;
  readonly shared: string;
  readonly gates: Gates;
  /** The sources the engine planned, in order. */
  readonly plans: string[];
  /** The `meta` of every `branchSet` written. */
  readonly writes: unknown[];
  /** What the workflow warned. */
  readonly warned: string[];
  /** A second `Reviews` over the same `control.db` and engine: a restart, its writers unbound. */
  restarted(): Reviews;
  commitAs(author: string, txId: string, branch?: string): Promise<void>;
}

/** A project whose `main` holds an asset and whose `shared` branch A's session made. */
async function fixture(): Promise<Fixture> {
  const root = mkdtempSync(join(tmp, "fx-"));
  mkdirSync(join(root, "sd"));
  mkdirSync(join(root, "control"));
  const e = await Engine.create(join(root, "sd"), join(root, "p"), "Demo", "30");
  engines.push(e);
  await e.commit(JSON.stringify({ txId: "m0", author: "u", branch: "main", baseRev: 0, schemaVersion: SCHEMA_VERSION, ops: [addAsset()] }));
  const shared = (JSON.parse(await e.branchCreate(JSON.stringify({ txId: "b-shared", author: A, name: "shared", from: "main" }))) as { branchInfo: BranchView }).branchInfo.id;
  const gates: Gates = {};
  const plans: string[] = [];
  const writes: unknown[] = [];
  const hook = (k: keyof Gates) =>
    Effect.suspend(() => {
      const g = gates[k];
      delete gates[k];
      return g === undefined ? Effect.void : Effect.flatMap(Effect.promise(g), (r) => (r === "fail" ? Effect.fail(finError("INTERNAL", `gated ${k}`, {})) : Effect.void));
    });
  const base = engineOf(e);
  const isArchive = (op: string, payload: unknown) => op === "branchSet" && String((payload as { txId?: unknown }).txId).endsWith(".archive");
  const engine: ReviewEngine = {
    ...base,
    branches: (p) => Effect.tap(base.branches(p), () => hook("afterBranches")),
    plan: (p, from, into, include) => Effect.andThen(Effect.andThen(Effect.sync(() => plans.push(from)), hook("beforePlan")), Effect.tap(base.plan(p, from, into, include), () => hook("afterPlan"))),
    write: (p, op, payload, meta) => {
      if (op === "branchSet") writes.push(meta);
      return isArchive(op, payload) ? Effect.andThen(hook("beforeArchive"), Effect.tap(base.write(p, op, payload, meta), () => hook("afterArchive"))) : base.write(p, op, payload, meta);
    },
  };
  const control = openControlStore(join(root, "control"), { serverId: "sid-1", checkpoint: false });
  controls.push(control);
  const reviews = makeReviews(control, { engine });
  const warned: string[] = [];
  (reviews.workflow as unknown as { warn: (m: string) => void }).warn = (m) => void warned.push(m);
  const commitAs = async (author: string, txId: string, branch = shared) => {
    await e.commit(JSON.stringify({ txId, author, branch, baseRev: await e.head(branch), schemaVersion: SCHEMA_VERSION, ops: [asset(txId)] }));
  };
  return { e, control, reviews, w: reviews.workflow, shared, gates, plans, writes, warned, restarted: () => makeReviews(control, { engine }), commitAs };
}

const person = callerOf(LOCAL, { actor: { kind: "user" } }, "socket");
const request = (f: Fixture, more: object = {}) => run(f.w.request(person, { projectId: P, source: f.shared, title: "Please look", ...more }));
const mergeAll = async (f: Fixture, item: ReviewItem, idemKey: string) =>
  (await run(mergeReview(f.w, person, { itemId: item.id, expect: f.reviews.store.get(item.id)!.snapshot!, idemKey, acceptPending: true }))).archived;
const state = async (f: Fixture) => (JSON.parse(await f.e.branches(true)) as BranchView[]).find((b) => b.id === f.shared)!.state;
/** The `branchSet` records on `branch`'s own log (the shared branch by default): `[txId, author]`. */
const branchSets = async (f: Fixture, branch: string = f.shared) =>
  (JSON.parse(await f.e.opsSince(branch, 0)) as CommittedTx[]).filter((r) => r.link?.kind === "branchSet").map((r) => [r.tx.txId, r.tx.author]);
const restore = (f: Fixture, txId: string) => f.e.branchSet(JSON.stringify({ txId, author: "ann", branch: f.shared, archived: false }));
const sweep = (f: Fixture, w: ReviewWorkflow = f.w) => Effect.runPromise(sweepArchives(w, P));
const mergedItem = (f: Fixture) => f.reviews.store.list(P, { state: "merged" })[0]!;
const sweepKey = (f: Fixture) => `${mergedItem(f).id}.sweep.archive`;

/** `shared` (A's `a1`) merged into `main` with B live, so the merge deferred its archive; B then ended with no check. */
async function deferred(): Promise<Fixture> {
  const f = await fixture();
  f.w.bindWriters(() => [B]);
  await f.commitAs(A, "a1");
  expect(await mergeAll(f, (await request(f)).item, "m1")).toBe(false);
  f.w.bindWriters(() => []);
  f.plans.length = 0;
  return f;
}

/** Gate `k` of `f`: `reached` when hit, the call held until `release` (`"fail"` fails it). */
function pause(f: Fixture, k: keyof Gates) {
  let reached!: () => void;
  let release!: (r?: "fail") => void;
  const at = new Promise<void>((r) => (reached = r));
  const held = new Promise<"fail" | void>((r) => (release = r));
  f.gates[k] = () => (reached(), held);
  return { reached: at, release };
}

const protect = (f: Fixture, ids: string[]) =>
  run(f.reviews.gate.exclusive(P, Effect.sync(() => void f.reviews.store.setPolicy(P, { protected: ids, requireReview: false, autoMerge: { enabled: false } }))));

describe("the load sweep (#367)", () => {
  test("a root whose last end was never checked: archived by the system with the newest merged item's key, then marked", async () => {
    const f = await deferred();
    expect(await sweep(f)).toEqual([f.shared]);
    expect(await state(f)).toBe("archived");
    expect(await branchSets(f)).toEqual([[sweepKey(f), SYSTEM]]);
    expect(f.writes).toEqual([{ actor: { kind: "system" }, guard: { allowBranches: [f.shared], denyBranches: ["main"] } }]);
    expect(f.reviews.store.sourceArchived(mergedItem(f).id)).toBe(true);
    expect(f.plans).toEqual([f.shared]);
    // Archived: not a candidate again.
    expect(await sweep(f)).toEqual([]);
    expect(f.plans).toEqual([f.shared]);
  });

  test("the service's load re-derives, then sweeps", async () => {
    const f = await deferred();
    const started = startReviews(f.control, { engine: f.w.engine });
    started.reviews.workflow.bindWriters(() => []);
    started.opened(P);
    for (let i = 0; i < 200 && (await state(f)) !== "archived"; i++) await tick();
    expect(await state(f)).toBe("archived");
    expect(await branchSets(f)).toEqual([[sweepKey(f), SYSTEM]]);
  });

  test("writers unbound, an interrupted writer, an open item, a protected root or entries left: not archived", async () => {
    const f = await deferred();
    // A restart before the agent side bound its writers: no sweep, no plan.
    expect(await sweep(f, f.restarted().workflow)).toEqual([]);
    // Recovery leaves a session interrupted, which is live.
    f.w.bindWriters(() => [A]);
    expect(await sweep(f)).toEqual([]);
    f.w.bindWriters(() => []);
    // An open item of any target.
    const open = f.reviews.store.open({ projectId: P, kind: "branchReview", source: f.shared, target: "main", title: "Open", requestedBy: { principal: "u" } });
    expect(await sweep(f)).toEqual([]);
    expect(f.plans).toEqual([]);
    f.reviews.store.setState(open.id, "dismissed", "u");
    // A protected root: refused, one warning, nothing undone.
    await protect(f, ["main", f.shared]);
    expect(await sweep(f)).toEqual([]);
    expect(f.warned).toHaveLength(1);
    expect(f.warned[0]).toContain("in the sweep");
    expect(f.warned[0]).toContain("is protected");
    expect(f.w.marks.held(P, f.shared)).toBe(false);
    await protect(f, ["main"]);
    // A record left to merge.
    await f.commitAs(A, "a2");
    expect(await sweep(f)).toEqual([]);
    expect(await state(f)).not.toBe("archived");
    expect(await branchSets(f)).toEqual([]);
  });

  test("a root a person restored after a merge's, an end's, the sweep's or their own archive is left alone on every later load", async () => {
    // At the merge: a sole writer, nobody live.
    const atMerge = await fixture();
    atMerge.w.bindWriters(() => []);
    await atMerge.commitAs(A, "a1");
    expect(await mergeAll(atMerge, (await request(atMerge)).item, "m1")).toBe(true);
    // At the end.
    const atEnd = await deferred();
    expect(await run(atEnd.w.archiveFinished(P, atEnd.shared, SA))).toBe(true);
    // The sweep's.
    const swept = await deferred();
    expect(await sweep(swept)).toEqual([swept.shared]);
    // A person's, observed as `branch.set`'s handler does.
    const own = await deferred();
    await own.e.branchSet(JSON.stringify({ txId: "ann-archive", author: "ann", branch: own.shared, archived: true }));
    await Effect.runPromise(own.w.observeArchived(P, own.shared, "local:local"));
    for (const f of [atMerge, atEnd, swept, own]) {
      expect(await state(f)).toBe("archived");
      await restore(f, "ann-restore");
      for (let load = 0; load < 2; load++) expect(await sweep(f)).toEqual([]);
      expect(await state(f)).not.toBe("archived");
    }
  });

  test("the sweep's replay after a restore, the mark lost (an older control.db): false, the root stays restored", async () => {
    const f = await deferred();
    expect(await sweep(f)).toEqual([f.shared]);
    await restore(f, "ann-restore");
    f.control.db.prepare("UPDATE reviews SET sourceArchived = 0").run();
    // The same key: fin-store answers the stored record.
    expect(await sweep(f)).toEqual([]);
    expect(await state(f)).not.toBe("archived");
    expect(await branchSets(f)).toEqual([
      [sweepKey(f), SYSTEM],
      ["ann-restore", "ann"],
    ]);
  });

  test("a policy write between the plan and the write is read: refused; one that starts during the write waits for it", async () => {
    const f = await deferred();
    f.gates.afterPlan = () => protect(f, ["main", f.shared]);
    expect(await sweep(f)).toEqual([]);
    expect(f.warned.join("\n")).toContain("is protected");
    expect(await state(f)).not.toBe("archived");
    await protect(f, ["main"]);
    const gate = pause(f, "beforeArchive");
    const swept = sweep(f);
    await gate.reached;
    let landed = false;
    const policy = protect(f, ["main", f.shared]).then(() => (landed = true));
    await tick();
    expect(landed).toBe(false);
    gate.release();
    expect(await swept).toEqual([f.shared]);
    await policy;
    expect(landed).toBe(true);
    expect(await state(f)).toBe("archived");
  });

  test("a write that fails releases the mark: a later load archives", async () => {
    const f = await deferred();
    f.gates.beforeArchive = async () => "fail";
    expect(await sweep(f)).toEqual([]);
    expect(f.warned.join("\n")).toContain("gated beforeArchive");
    expect(f.w.marks.held(P, f.shared)).toBe(false);
    expect(await sweep(f)).toEqual([f.shared]);
  });

  test(`${SWEEP_MAX + 1} candidates: ${SWEEP_MAX} plans per load, newest merge first, the rest on the next`, async () => {
    const root = mkdtempSync(join(tmp, "fake-"));
    const control = openControlStore(root, { serverId: "sid-1", checkpoint: false });
    controls.push(control);
    const n = SWEEP_MAX + 1;
    const roots: BranchView[] = Array.from({ length: n }, (_, i) => ({ id: `br${i + 1}`, name: `agent.editor-${i + 1}`, display: `agent.editor-${i + 1}`, author: `agent:editor:s${i + 1}`, forkSeq: 1, head: 2, parent: "main", state: "active" }));
    const planned: string[] = [];
    const plan = (from: string, into: string): ReviewPlan => ({ conflicts: [], truncated: false, sourceHead: { branch: from, seq: 2 }, targetHead: { branch: into, seq: 1 }, entries: [] }) as unknown as ReviewPlan;
    const engine: ReviewEngine = {
      resolveBranch: (_p, ref) => Effect.succeed(ref),
      branches: () => Effect.succeed(roots),
      drops: () => Effect.succeed([]),
      plan: (_p, from, into) => Effect.sync(() => (planned.push(from), plan(from, into))),
      write: (_p, _op, payload) =>
        Effect.sync(() => {
          const b = roots.find((r) => r.id === (payload as unknown as { branch: string }).branch)!;
          (b as { state: string }).state = "archived";
          return {};
        }),
    };
    let now = 1_800_000_000_000;
    const r = makeReviews(control, { engine, clock: () => ++now });
    r.workflow.bindWriters(() => []);
    for (const b of roots) {
      const item = r.store.open({ projectId: P, kind: "branchReview", source: b.id, target: "main", title: "Done", requestedBy: { principal: "u" } });
      r.store.setState(item.id, "merged", "u");
    }
    const first = await Effect.runPromise(sweepArchives(r.workflow, P));
    const newestFirst = roots.map((b) => b.id).reverse();
    expect(planned).toEqual(newestFirst.slice(0, SWEEP_MAX));
    expect(first).toEqual(newestFirst.slice(0, SWEEP_MAX));
    planned.length = 0;
    expect(await Effect.runPromise(sweepArchives(r.workflow, P))).toEqual(["br1"]);
    expect(planned).toEqual(["br1"]);
  });
});

describe("the sweep's memory and its candidates (#367 review)", () => {
  const newestMerged = (f: Fixture, source = f.shared) => f.reviews.store.list(P, { state: "merged" }).filter((i) => i.source === source)[0]!;

  test("a replayed archive (fin-store answers the stored record, the root stays restored) marks nothing: a later deferred merge is swept", async () => {
    const f = await deferred();
    const archive = JSON.stringify({ txId: "ann-archive", author: "ann", branch: f.shared, archived: true });
    await f.e.branchSet(archive);
    await Effect.runPromise(f.w.observeArchived(P, f.shared, "local:local"));
    await restore(f, "ann-restore");
    // A newer review merges with B live: its archive deferred.
    await f.commitAs(A, "a2");
    f.w.bindWriters(() => [B]);
    expect(await mergeAll(f, (await request(f)).item, "m2")).toBe(false);
    f.w.bindWriters(() => []);
    // The person's `branch.set` replayed: observed as `branch.set`'s handler does, the root active.
    await f.e.branchSet(archive);
    expect(await state(f)).not.toBe("archived");
    await Effect.runPromise(f.w.observeArchived(P, f.shared, "local:local"));
    const newest = newestMerged(f);
    expect(f.reviews.store.sourceArchived(newest.id)).toBe(false);
    expect(await sweep(f)).toEqual([f.shared]);
    expect((await branchSets(f)).at(-1)).toEqual([`${newest.id}.sweep.archive`, SYSTEM]);
  });

  test("a restore committed after the end's write, before its read: false, the planned item marked, the next load leaves it restored", async () => {
    const f = await deferred();
    const gate = pause(f, "afterArchive");
    const ended = run(f.w.archiveFinished(P, f.shared, SA));
    await gate.reached;
    await restore(f, "ann-restore");
    gate.release();
    expect(await ended).toBe(false);
    expect(f.reviews.store.sourceArchived(mergedItem(f).id)).toBe(true);
    expect(await sweep(f)).toEqual([]);
    expect(await state(f)).not.toBe("archived");
    expect(f.w.marks.held(P, f.shared)).toBe(false);
  });

  test("an end planned against an older review marks the newest merged one at its write: a restore before its read is left alone", async () => {
    const f = await deferred();
    const older = mergedItem(f);
    const written = pause(f, "afterArchive");
    f.gates.afterPlan = async () => {
      // A newer review of the root into the same target merges nothing new (the head stays), its archive deferred.
      f.w.bindWriters(() => [B]);
      expect(await mergeAll(f, (await request(f)).item, "m2")).toBe(false);
      f.w.bindWriters(() => []);
    };
    const ended = run(f.w.archiveFinished(P, f.shared, SA));
    await written.reached;
    await restore(f, "ann-restore");
    written.release();
    expect(await ended).toBe(false);
    const newest = mergedItem(f);
    expect(newest.id).not.toBe(older.id);
    expect(f.reviews.store.sourceArchived(newest.id)).toBe(true);
    expect(await sweep(f)).toEqual([]);
    expect(await state(f)).not.toBe("archived");
  });

  test("a review merge's archive confirmed by its own read is marked, though a restore lands before the observer", async () => {
    const f = await fixture();
    f.w.bindWriters(() => []);
    await f.commitAs(A, "a1");
    const { item } = await request(f);
    // After the merge's archive commits, its confirming read returns, then a person restores.
    f.gates.afterArchive = async () => void (f.gates.afterBranches = async () => void (await restore(f, "ann-restore")));
    expect(await mergeAll(f, item, "m1")).toBe(true);
    expect(await state(f)).not.toBe("archived");
    expect(f.reviews.store.sourceArchived(item.id)).toBe(true);
    expect(await sweep(f)).toEqual([]);
    expect(await state(f)).not.toBe("archived");
  });

  test("a restore right after a review merge's archive commits, before the merge reads the branch: the item marked, left alone", async () => {
    const f = await fixture();
    f.w.bindWriters(() => []);
    await f.commitAs(A, "a1");
    const { item } = await request(f);
    f.gates.afterArchive = async () => void (await restore(f, "ann-restore"));
    expect(await mergeAll(f, item, "m1")).toBe(false);
    expect(await state(f)).not.toBe("archived");
    expect(f.reviews.store.sourceArchived(item.id)).toBe(true);
    expect(await sweep(f)).toEqual([]);
    expect(await state(f)).not.toBe("archived");
  });

  test("a candidate is read again before its plan: a newer review merged meanwhile gives its own key", async () => {
    const f = await fixture();
    const live: string[] = [B];
    f.w.bindWriters(() => [...live]);
    const second = (JSON.parse(await f.e.branchCreate(JSON.stringify({ txId: "b-second", author: A, name: "second", from: "main" }))) as { branchInfo: BranchView }).branchInfo.id;
    await f.commitAs(A, "a1");
    expect(await mergeAll(f, (await request(f)).item, "m1")).toBe(false);
    // Merged last: the load plans it first.
    await f.commitAs(A, "s1", second);
    expect(await mergeAll(f, (await request(f, { source: second })).item, "m2")).toBe(false);
    live.length = 0;
    f.gates.afterPlan = async () => {
      // While `second` is planned, a newer review of `shared` merges, its archive deferred.
      live.push(B);
      await f.commitAs(A, "a2");
      expect(await mergeAll(f, (await request(f)).item, "m3")).toBe(false);
      live.length = 0;
    };
    expect(await sweep(f)).toEqual([second, f.shared]);
    const newest = newestMerged(f);
    expect(newest.mergeId).toBe("m3");
    // Each archive is on its own root's log (the sweep's answer above gives their order).
    expect(await branchSets(f, second)).toEqual([[`${newestMerged(f, second).id}.sweep.archive`, SYSTEM]]);
    expect(await branchSets(f)).toEqual([[`${newest.id}.sweep.archive`, SYSTEM]]);
  });

  test("a newer merge into the same target between the plan and the write: not archived under the older key", async () => {
    const f = await deferred();
    f.gates.afterPlan = async () => {
      // Nothing new on the root (its head stays): a newer review of it merges nothing, deferred.
      f.w.bindWriters(() => [B]);
      expect(await mergeAll(f, (await request(f)).item, "m2")).toBe(false);
      f.w.bindWriters(() => []);
    };
    expect(await sweep(f)).toEqual([]);
    expect(await state(f)).not.toBe("archived");
    expect(await branchSets(f)).toEqual([]);
    expect(f.w.marks.held(P, f.shared)).toBe(false);
    const newest = newestMerged(f);
    expect(newest.mergeId).toBe("m2");
    expect(await sweep(f)).toEqual([f.shared]);
    expect(await branchSets(f)).toEqual([[`${newest.id}.sweep.archive`, SYSTEM]]);
  });
});

describe("refused roots (#367 review)", () => {
  test("a root this server swept without archiving it since its merge is planned after the others", async () => {
    const control = openControlStore(mkdtempSync(join(tmp, "fake-")), { serverId: "sid-1", checkpoint: false });
    controls.push(control);
    const roots: BranchView[] = [1, 2, 3].map((i) => ({ id: `br${i}`, name: `agent.editor-${i}`, display: `agent.editor-${i}`, author: `agent:editor:s${i}`, forkSeq: 1, head: 2, parent: "main", state: "active" }));
    const planned: string[] = [];
    const left = new Set(["br1"]);
    const refusing = new Set(["br3"]);
    const engine: ReviewEngine = {
      resolveBranch: (_p, ref) => Effect.succeed(ref),
      branches: () => Effect.succeed(roots),
      drops: () => Effect.succeed([]),
      plan: (_p, from, into) =>
        Effect.sync(() => {
          planned.push(from);
          const entries = left.has(from) ? [{ origin: "t", txId: "t", branch: from, seq: 2, kind: "edit", author: "a", status: "willMerge" }] : [];
          return { conflicts: [], truncated: false, sourceHead: { branch: from, seq: 2 }, targetHead: { branch: into, seq: 1 }, entries } as unknown as ReviewPlan;
        }),
      write: (_p, _op, payload) => {
        const b = roots.find((r) => r.id === (payload as unknown as { branch: string }).branch)!;
        if (refusing.has(b.id)) return Effect.fail(finError("INVALID_OP", "branch is protected", {}));
        (b as { state: string }).state = "archived";
        return Effect.succeed({});
      },
    };
    let now = 1_800_000_000_000;
    const r = makeReviews(control, { engine, clock: () => ++now });
    (r.workflow as unknown as { warn: (m: string) => void }).warn = () => undefined;
    // br1's writer is live at the first load: no candidate then.
    let live = true;
    r.workflow.bindWriters((_p, b) => (live && b === "br1" ? ["agent:editor:s1"] : []));
    for (const b of roots) r.store.setState(r.store.open({ projectId: P, kind: "branchReview", source: b.id, target: "main", title: "Done", requestedBy: { principal: "u" } }).id, "merged", "u");
    // Newest merge first: br3 refused, br2 archived.
    expect(await Effect.runPromise(sweepArchives(r.workflow, P))).toEqual(["br2"]);
    expect(planned).toEqual(["br3", "br2"]);
    planned.length = 0;
    live = false;
    // br3, tried since its merge, goes after br1 (merged before it); br1's record left keeps it.
    expect(await Effect.runPromise(sweepArchives(r.workflow, P))).toEqual([]);
    expect(planned).toEqual(["br1", "br3"]);
    planned.length = 0;
    // Both tried now: newest merge first again.
    expect(await Effect.runPromise(sweepArchives(r.workflow, P))).toEqual([]);
    expect(planned).toEqual(["br3", "br1"]);
  });
});

describe("the sweep after a request (#367)", () => {
  test("a request in flight at the end whose plan then fails: the end does not archive, the request's sweep does, by its key", async () => {
    const f = await deferred();
    const gate = pause(f, "beforePlan");
    const asked = fail(f.w.request(person, { projectId: P, source: f.shared, title: "Please look" }));
    await gate.reached;
    expect(await run(f.w.archiveFinished(P, f.shared, SA))).toBe(false);
    gate.release("fail");
    expect((await asked).message).toBe("gated beforePlan");
    await f.w.sweeps.settled();
    expect(await state(f)).toBe("archived");
    expect(await branchSets(f)).toEqual([[sweepKey(f), SYSTEM]]);
    expect(f.w.marks.held(P, f.shared)).toBe(false);
  });

  test("a request that opens an item, or one of a source never merged: no sweep, no plan", async () => {
    const f = await deferred();
    await f.commitAs(A, "a2");
    const { item } = await request(f);
    expect(item.state).toBe("open");
    const made = f.plans.length;
    await f.w.sweeps.settled();
    expect(f.plans).toHaveLength(made);
    const never = await fixture();
    never.w.bindWriters(() => []);
    await never.commitAs(A, "a1");
    expect(await fail(never.w.request(person, { projectId: P, source: never.shared, into: never.shared, title: "Please look" }))).toMatchObject({ details: { reason: "sameBranch" } });
    await never.w.sweeps.settled();
    expect(never.plans).toEqual([]);
    expect(await state(never)).not.toBe("archived");
  });
});
