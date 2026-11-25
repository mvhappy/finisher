// Branch and history RPCs through the ProjectRegistry (plan 4B Task 18): hubs are keyed by
// branch id, every record of a result reaches its own branch's hub in rev order, dry runs
// publish nothing. Undo per person (arch D44, #309): a device undoes the local `fin`'s edit, and
// through the chain a person's principal neither stores a client `stack` nor writes as a session.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, type Principal, SCOPES } from "@finisher/contracts";
import type { BranchCreated, CommittedTx, HistoryResult, MergeReport, RecoverReport } from "@finisher/core-types";
import { Effect, Exit, Fiber, Scope, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { publishResult } from "../src/history.ts";
import { Hubs } from "../src/hubs.ts";
import { LOCAL } from "../src/principal.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { chainHarness } from "./support/chain-harness.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";

let tmp: string;
let scope: Scope.Closeable | undefined;
let r: ProjectRegistryShape;
let projectId: string;
/** What `project()` minted: ids carry the device tag (`a1_7kq3`), so tests read them back. */
let asset: string;
let clip: string;

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-history-"));
  scope = Effect.runSync(Scope.make());
  r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"))));
});

afterEach(async () => {
  if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
  scope = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const failure = (e: Effect.Effect<unknown, FinError>): Promise<FinError> => Effect.runPromise(Effect.flip(e));
const author = "ann";

/** A project with the asset (rev 1) and one clip `clip` (rev 2) on main. */
async function project(dir = join(tmp, "p")): Promise<string> {
  projectId = (await run(r.create(dir, "Demo", "30"))).projectId;
  asset = (await run(r.commit(projectId, tx("t-asset", 0, [addAsset()])))).bindings.$a!;
  clip = (await run(r.commit(projectId, tx("t-c1", 1, [insert(0, 5, asset)])))).bindings.$c!;
  return projectId;
}

const branchTx = (id: string, branch: string, baseRev: number, ops: unknown[]) => ({ ...tx(id, baseRev, ops), branch });
const edit = (at: number) => ({ op: "clip.insert", id: "$c", track: "t1", at: String(at), asset, sourceIn: "0", duration: "5" });

const create = (txId: string, name: string, extra: object = {}) =>
  run(r.history(projectId, "branchCreate", { projectId, txId, author, name, from: "main", ...extra })) as Promise<BranchCreated>;

/** Collects the revs a subscription delivers. */
function watch(branch: string, fromRev: number) {
  const seen: CommittedTx[] = [];
  const fiber = Effect.runFork(Stream.runForEach(r.subscribe(projectId, branch, fromRev), (c) => Effect.sync(() => seen.push(c))));
  return {
    seen,
    revs: () => seen.map((c) => c.rev),
    stop: () => Effect.runPromise(Fiber.interrupt(fiber)),
    exit: () => Effect.runPromise(Fiber.await(fiber)),
  };
}
const settle = () => new Promise((res) => setTimeout(res, 150));
const until = async (f: () => boolean, what: string) => {
  const end = Date.now() + 5_000;
  while (!f()) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((res) => setTimeout(res, 25));
  }
};

describe("branch and history RPCs", () => {
  test("branch.create then branch.list (all)", async () => {
    await project();
    const made = await create("b1", "feature");
    const br = made.branchInfo.id;
    expect(br).toMatch(/^br1_[0-9a-hjkmnp-tv-z]{4}$/);
    expect(made.branchInfo).toMatchObject({ name: "feature", parent: "main", forkSeq: 2 });
    expect((await run(r.branches(projectId, false))).branches.map((b) => b.id)).toEqual(["main", br]);
    await run(r.history(projectId, "branchSet", { projectId, txId: "s1", author, branch: "feature", archived: true }));
    expect((await run(r.branches(projectId, false))).branches.map((b) => b.id)).toEqual(["main"]);
    const all = (await run(r.branches(projectId, true))).branches;
    expect(all.map((b) => [b.id, b.state])).toEqual([
      ["main", "active"],
      [br, "archived"],
    ]);
  });

  test("commit on a branch publishes only to that branch", async () => {
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    // The branch's own `branch` record is its rev 3 (forkSeq + 1); main's head stays at 2.
    const onMain = watch("main", 2);
    const onBranch = watch(br, 3);
    await settle();
    await run(r.commit(projectId, branchTx("t-b1", br, 3, [edit(10)])));
    await until(() => onBranch.revs().length === 1, "the branch's rev");
    await settle();
    expect(onBranch.revs()).toEqual([4]);
    expect(onBranch.seen[0]!.tx.branch).toBe(br);
    expect(onMain.revs()).toEqual([]);
    await onMain.stop();
    await onBranch.stop();
  });

  test("merge publishes each record to the target hub in rev order", async () => {
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    await run(r.commit(projectId, branchTx("t-b1", br, 3, [edit(10)])));
    await run(r.commit(projectId, branchTx("t-b2", br, 4, [edit(20)])));
    const onMain = watch("main", 2);
    const onBranch = watch(br, 5);
    await settle();
    const report = (await run(
      r.history(projectId, "merge", { projectId, txId: "m1", author, from: "feature", into: "main" }),
    )) as MergeReport;
    expect(report.committed.map((c) => c.tx.txId)).toEqual(["m1-1", "m1-2"]);
    await until(() => onMain.revs().length === 2, "the merge records");
    expect(onMain.revs()).toEqual([3, 4]);
    expect(onMain.seen.map((c) => c.tx.txId)).toEqual(["m1-1", "m1-2"]);
    expect(onBranch.revs()).toEqual([]);
    await onMain.stop();
    await onBranch.stop();
  });

  test("undo conflict is CONFLICT with details.conflicts", async () => {
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    await run(r.commit(projectId, branchTx("t-b1", br, 3, [{ op: "clip.delete", clip }])));
    await run(r.commit(projectId, { ...tx("t-m", 2, [{ op: "clip.delete", clip }]), author: SESSION }));
    const err = await failure(r.history(projectId, "merge", { projectId, txId: "m1", author, from: br, into: "main" }));
    expect(err.code).toBe("CONFLICT");
    expect(Array.isArray((err.details as { conflicts?: unknown }).conflicts)).toBe(true);
    // Undoing an insert whose clip an agent session removed meanwhile (not a unit of the
    // person's, arch D44): refused, nothing published.
    const onMain = watch("main", 3);
    await settle();
    const undo = await failure(r.history(projectId, "undo", { projectId, txId: "u1", author: "test", branch: "main" }));
    expect(undo.code).toBe("CONFLICT");
    expect(Array.isArray((undo.details as { conflicts?: unknown }).conflicts)).toBe(true);
    await settle();
    expect(onMain.revs()).toEqual([]);
    await onMain.stop();
  });

  test("dryRun publishes nothing", async () => {
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    await run(r.commit(projectId, branchTx("t-b1", br, 3, [edit(10)])));
    const onMain = watch("main", 2);
    await settle();
    const dry = (await run(
      r.history(projectId, "merge", { projectId, txId: "m1", author, from: "feature", into: "main", dryRun: true }),
    )) as MergeReport;
    expect(dry.dryRun).toBe(true);
    expect(dry.committed).toHaveLength(1);
    const cp = await run(r.history(projectId, "checkpoint", { projectId, txId: "c0", author, branch: "main", name: "v0", dryRun: true }));
    expect((cp as CommittedTx).tx.txId).toBe("c0");
    const branch = (await run(
      r.history(projectId, "branchCreate", { projectId, txId: "b2", author, name: "later", from: "main", dryRun: true }),
    )) as BranchCreated;
    expect(branch.dryRun).toBe(true);
    await settle();
    expect(onMain.revs()).toEqual([]);
    expect(await Effect.runPromise(Effect.map(r.snapshot(projectId, "main"), (s) => s.rev))).toBe(2);
    // The real one publishes.
    await run(r.history(projectId, "merge", { projectId, txId: "m1", author, from: "feature", into: "main" }));
    await until(() => onMain.revs().length === 1, "the merge");
    await onMain.stop();
  });

  test("ops.subscribe by branch name resolves to the id", async () => {
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    const byName = watch("feature", 3);
    const byId = watch(br, 3);
    await settle();
    await run(r.commit(projectId, branchTx("t-b1", "feature", 3, [edit(10)])));
    await until(() => byName.revs().length === 1 && byId.revs().length === 1, "the rev on both");
    expect(byName.revs()).toEqual([4]);
    expect((await run(r.snapshot(projectId, "feature"))).rev).toBe(4);
    expect(r.hubCount().ops).toBe(1);
    const missing = await Effect.runPromise(Effect.flip(Stream.runCollect(r.subscribe(projectId, "nope", 0))));
    expect((missing as FinError).code).toBe("BRANCH_NOT_FOUND");
    await byName.stop();
    await byId.stop();
  });

  test("a cascaded branch's rewind ends its subscribers", async () => {
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    await run(r.commit(projectId, branchTx("t-b1", br, 3, [edit(10)])));
    const sub = watch("feature", 0);
    const main = watch("main", 0);
    // The branch's backlog: main's 1..2, its own `branch` record (3) and its edit (4).
    await until(() => sub.revs().length === 4 && main.revs().length === 2, "the backlogs");
    // The events an import's cascade emits name the branch by id.
    r.engineOf(projectId)!.emitRewoundForTest(br, 3);
    const exit = await sub.exit();
    expect(Exit.isFailure(exit)).toBe(true);
    const error = Exit.isFailure(exit) ? (exit.cause.reasons.find((x) => x._tag === "Fail") as { error: FinError }).error : undefined;
    expect(error?.code).toBe("HISTORY_REWOUND");
    expect(error?.details).toMatchObject({ branch: br, rev: 3 });
    expect(Exit.isFailure(await Promise.race([main.exit(), settle().then(() => Exit.void)]))).toBe(false);
    await main.stop();
  });

  test("undo, redo and revert publish their records", async () => {
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    await run(r.commit(projectId, branchTx("t-b1", br, 3, [edit(10)])));
    await run(r.history(projectId, "merge", { projectId, txId: "m1", author, from: "feature", into: "main" }));
    const onMain = watch("main", 2);
    await until(() => onMain.revs().length === 1, "the merge in the backlog");
    const undo = (await run(r.history(projectId, "undo", { projectId, txId: "u1", author, branch: "main" }))) as HistoryResult;
    const redo = (await run(r.history(projectId, "redo", { projectId, txId: "r1", author, branch: "main" }))) as HistoryResult;
    const revert = (await run(r.history(projectId, "revert", { projectId, txId: "v1", author, mergeId: "m1", branch: "main" }))) as HistoryResult;
    expect([undo.committed.length, redo.committed.length, revert.committed.length]).toEqual([1, 1, 1]);
    await until(() => onMain.revs().length === 4, "undo, redo, revert");
    expect(onMain.seen.map((c) => c.tx.txId)).toEqual(["m1-1", "u1", "r1", "v1"]);
    await onMain.stop();
  });

  test("project.recover lists, then a create publishes every committed record to its own branch, in rev order", async () => {
    await project();
    const listed = (await run(r.history(projectId, "recover", { projectId }))) as RecoverReport;
    expect(listed).toMatchObject({ groups: [], created: [], committed: [], imported: 0, dryRun: false });
    expect((await failure(r.history(projectId, "recover", { projectId, txId: "rec", author, create: "nope" }))).code).toBe("NOT_FOUND");

    // A result whose records span several branches (main's and two new branches', each new one
    // led by its own `branch` record), in write order. Each goes to its branch's hub, lowest rev first.
    const rec = (branch: string, rev: number): CommittedTx =>
      ({ rev, tx: { txId: `rec-${branch}-${rev}`, branch }, bindings: {}, diff: {} }) as unknown as CommittedTx;
    const report = { groups: [], created: [], imported: 0, manual: null, dryRun: false, committed: [rec("main", 9), rec("br7", 3), rec("br7", 4), rec("main", 10), rec("br8", 5)] };
    const hubs = new Hubs(16);
    const published: string[] = [];
    const gens: Array<number | undefined> = [];
    hubs.publishTx = (_projectId, c, g) => void (published.push(`${c.tx.branch}:${c.rev}`), gens.push(g?.n));
    const hooked: string[] = [];
    const written = <A>(result: A) => ({ result, generations: { main: { incarnation: "i", n: 2 }, br7: { incarnation: "i", n: 0 } } });
    expect(publishResult(hubs, "p", written(report), false, (c) => void hooked.push(c.tx.txId))).toBe(report);
    expect(published).toEqual(["br7:3", "br7:4", "br8:5", "main:9", "main:10"]);
    // Each record carries its own branch's generation (NODE-6); one not answered has none.
    expect(gens).toEqual([0, 0, undefined, 2, 2]);
    // And reaches the commit hook (NODE-4), after it is published.
    expect(hooked).toEqual(["rec-br7-3", "rec-br7-4", "rec-br8-5", "rec-main-9", "rec-main-10"]);
    // A dry run wrote nothing, whatever it lists; a bare record follows the request's flag.
    publishResult(hubs, "p", written({ ...report, dryRun: true }), false);
    publishResult(hubs, "p", written(rec("main", 11)), true);
    expect(published).toHaveLength(5);
    publishResult(hubs, "p", written(rec("main", 11)), false);
    expect(published.at(-1)).toBe("main:11");
  });

  test("merge and cherry-pick records reach the commit hook, as commits do (NODE-4)", async () => {
    if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
    scope = Effect.runSync(Scope.make());
    const hooked: CommittedTx[] = [];
    r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"), { onCommitted: (_p, c) => void hooked.push(c) })));
    await project();
    const br = (await create("b1", "feature")).branchInfo.id;
    await run(r.commit(projectId, branchTx("t-b1", br, 2, [edit(10)])));
    await run(r.commit(projectId, branchTx("t-b2", br, 3, [edit(20)])));
    await run(r.history(projectId, "merge", { projectId, txId: "m1", author, from: "feature", into: "main" }));
    await run(r.commit(projectId, branchTx("t-b3", br, 4, [edit(30)])));
    await run(r.history(projectId, "cherryPick", { projectId, txId: "p1", author, origin: "t-b3", into: "main" }));
    const seen = hooked.map((c) => `${c.tx.branch}:${c.tx.txId}`);
    expect(seen.filter((s) => /:(m1-|p1)/.test(s))).toEqual(["main:m1-1", "main:m1-2", "main:p1"]);
    expect(seen).toContain(`${br}:t-b3`);
    // A dry run reaches nobody.
    await run(r.history(projectId, "merge", { projectId, txId: "m2", author, from: "feature", into: "main", dryRun: true }));
    expect(hooked).toHaveLength(seen.length);
  });
});

/** An agent session's author (agent/reach.ts `sessionAuthor`). */
const SESSION = "agent:editor:01sess000000000000000000000";
const DEVICE: Principal = { kind: "device", id: "01dev00000000000000000000a", scopes: [...SCOPES], projects: "*", branches: "*", human: true };

/** The chain over the real registry: client 1 is the local `fin`, client 2 a paired device. */
function chained() {
  const projects = {
    isOpen: r.isOpen,
    dirOf: r.dirOf,
    resolveBranch: r.resolveBranch,
    branches: (id: string) => Effect.map(r.branches(id, true), (b) => b.branches),
  };
  const h = chainHarness({ 1: LOCAL, 2: DEVICE }, { projects }, () => ({
    "tx.commit": (p: { projectId: string; tx: unknown }) => r.commit(p.projectId, p.tx),
    "history.undo": (p: { projectId: string }) => r.history(p.projectId, "undo", p),
  }));
  const answer = async (client: number, tag: string, payload: unknown) => {
    const exit = await h.call(client, tag, payload);
    return Exit.isSuccess(exit) ? { ok: exit.value as never } : { err: (Exit.findErrorOption(exit) as { value: FinError }).value };
  };
  return { answer };
}

describe("undo per person through the chain (arch D44, #309)", () => {
  test("a device's history.undo takes the local fin's edit", async () => {
    await project();
    const c = chained();
    const e1 = (await c.answer(1, "tx.commit", { projectId, tx: { ...tx("e1", 2, [edit(10)]), author: "fin" } })).ok as unknown as CommittedTx;
    expect(e1.tx.author).toBe("fin");
    const u = (await c.answer(2, "history.undo", { projectId, txId: "u1", author: "fin", branch: "main" })).ok as unknown as HistoryResult;
    expect(u.undone).toEqual(["e1"]);
    // The chain stamps the device's own author; the record names no stack.
    expect(u.committed[0]!.tx.author).toBe(`device:${DEVICE.id}`);
    expect("stack" in u.committed[0]!.tx).toBe(false);
  });

  test("a client stack (or subject) in the payload is not stored", async () => {
    await project();
    const c = chained();
    const sent = { ...tx("e1", 2, [edit(10)]), author: "fin", stack: SESSION, subject: "owner" };
    const got = await c.answer(1, "tx.commit", { projectId, tx: sent });
    expect(got.err).toBeUndefined();
    const stored = (await run(r.txGet(projectId, "e1"))) as unknown as CommittedTx;
    expect("stack" in stored.tx || "subject" in stored.tx).toBe(false);
    // An undo naming a session's stack acts on the caller's own (the owner's).
    await run(r.commit(projectId, { ...tx("s1", 3, [edit(20)]), author: SESSION }));
    const u = (await c.answer(1, "history.undo", { projectId, txId: "u1", author: "fin", branch: "main", stack: SESSION })).ok as unknown as HistoryResult;
    expect(u.undone).toEqual(["e1"]);
    expect("stack" in u.committed[0]!.tx).toBe(false);
  });

  test("the native boundary refuses a tx naming stack or subject (fin-node parse_tx)", async () => {
    await project();
    for (const [key, value] of [["stack", SESSION], ["stack", "owner"], ["subject", "owner"]] as const) {
      const err = await failure(r.commit(projectId, { ...tx("n1", 2, [edit(10)]), [key]: value }));
      expect(err, key).toMatchObject({ code: "INVALID_OP", details: { path: key } });
    }
    expect((await run(r.snapshot(projectId, "main"))).rev).toBe(2);
  });

  test("a local caller sending a live session's exact author is refused reservedAuthor, and the session's stack is unchanged", async () => {
    await project();
    const c = chained();
    await run(r.commit(projectId, { ...tx("s1", 2, [edit(10)]), author: SESSION }));
    // Every write that takes an author refuses the session's, before anything is planned.
    const writes: ReadonlyArray<readonly [string, Record<string, unknown>]> = [
      ["tx.commit", { projectId, tx: { ...tx("x1", 3, [edit(20)]), author: SESSION } }],
      ["history.undo", { projectId, txId: "x2", author: SESSION, branch: "main" }],
      ["history.redo", { projectId, txId: "x4", author: SESSION, branch: "main" }],
      ["history.merge", { projectId, txId: "x5", author: SESSION, from: "main", into: "main" }],
      ["history.cherryPick", { projectId, txId: "x6", author: SESSION, origin: "s1", into: "main" }],
      ["history.revert", { projectId, txId: "x7", author: SESSION, mergeId: "m1", branch: "main" }],
    ];
    for (const [rpc, payload] of writes) {
      const refused = await c.answer(1, rpc, payload);
      expect(refused.err, rpc).toMatchObject({ code: "INVALID_REQUEST", details: { field: "author", reason: "reservedAuthor", author: SESSION } });
    }
    for (const author of ["mcp:01m", "plugin:p", "policy:autoMerge", "system:x"]) {
      const refused = await c.answer(1, "tx.commit", { projectId, tx: { ...tx("x3", 3, [edit(20)]), author } });
      expect(refused.err?.code, author).toBe("INVALID_REQUEST");
    }
    expect((await run(r.snapshot(projectId, "main"))).rev).toBe(3);
    // The session's own undo still finds its edit on top of its stack.
    const own = (await run(r.history(projectId, "undo", { projectId, txId: "su", author: SESSION, branch: "main" }))) as HistoryResult;
    expect(own.undone).toEqual(["s1"]);
    // A device's author is stamped, whatever it sends: not refused.
    const device = await c.answer(2, "tx.commit", { projectId, tx: { ...tx("d1", 4, [edit(30)]), author: SESSION } });
    expect((device.ok as unknown as CommittedTx).tx.author).toBe(`device:${DEVICE.id}`);
  });

  test("a local caller's own retry under its plain author still answers its record", async () => {
    await project();
    const c = chained();
    const body = { projectId, tx: { ...tx("e1", 2, [edit(10)]), author: "alice" } };
    const first = (await c.answer(1, "tx.commit", body)).ok as unknown as CommittedTx;
    const again = (await c.answer(1, "tx.commit", body)).ok as unknown as CommittedTx;
    expect([again.rev, again.tx.txId, again.tx.author]).toEqual([first.rev, "e1", "alice"]);
    const u = (await c.answer(1, "history.undo", { projectId, txId: "u1", author: "alice", branch: "main" })).ok as unknown as HistoryResult;
    const retry = (await c.answer(1, "history.undo", { projectId, txId: "u1", author: "alice", branch: "main" })).ok as unknown as HistoryResult;
    expect(retry.committed[0]!.rev).toBe(u.committed[0]!.rev);
  });
});
