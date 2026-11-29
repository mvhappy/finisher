// 6E Task 29: the aftermath derived from the log (`media/refresh-chain.ts`, `refresh-after.ts`).
// `refreshesOf` over crafted records; then real sequences of refreshes, undos and redos on the
// refresh's stack, a person's reverts (`fin asset refresh --undo`), their undos and redos and
// `fin undo --to`, each within one server run and across a restart (a fresh aftermath, the caches
// opened again), checked against the asset: its fingerprint, the vetted row, the declined files
// and each refresh's pin. And a merge that brought a refresh in, a review's drop, and a log too
// long to read. Real files, engine and probe (`support/refresh-harness.ts`).
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { MediaCache, probe } from "@finisher/fin-node";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { REFRESH_AUTHOR } from "../src/media/refresh.ts";
import { type AftermathRegistry, holderOf, RefreshAftermath } from "../src/media/refresh-after.ts";
import { type OriginOf, originEffect, readChains, refreshesOf } from "../src/media/refresh-chain.ts";
import { mediaRefresh } from "../src/media/refresh-rpc.ts";
import { writeEntry } from "./support/media-entry.ts";
import { setup, tx, useRefreshHarness, type S } from "./support/refresh-harness.ts";

useRefreshHarness();

/** A crafted record of `asset.update`s of asset `a` (`fp`) by `author`, linked by `link`. */
const rec = (rev: number, txId: string, author: string, fp?: string, link?: CommittedTx["link"]): CommittedTx =>
  ({ rev, tx: { txId, author, branch: "main", ops: fp === undefined ? [] : [{ op: "asset.update", id: "a", fingerprint: fp }] }, bindings: {}, diff: { changes: [] }, ...(link === undefined ? {} : { link }) }) as unknown as CommittedTx;
/** `copies`: copy txId → the refresh it copies (a txId: a refresh; else what its origin does). */
const on = (log: CommittedTx[], copies: Record<string, string | OriginOf> = {}) =>
  refreshesOf(log, "a", new Map(Object.entries(copies).map(([k, v]) => [k, typeof v === "string" ? { kind: "refresh" as const, root: { txId: v, branch: "feature", rev: 1 } } : v]))).map((r) => [r.txId, r.inEffect]);

describe("refreshesOf", () => {
  test("an_undo_of_a_refresh_and_its_revert_together_and_its_redo", () => {
    const log = [rec(1, "f1", REFRESH_AUTHOR, "B"), rec(2, "refresh-undo-x.a.f1", "owner", "A")];
    expect(on(log)).toEqual([["f1", false]]);
    // `fin undo --to` over the refresh's stack is not a person's; an undo naming both (newest first) leaves it off.
    log.push(rec(3, "u1", "owner", "A", { kind: "undo", undoes: ["refresh-undo-x.a.f1", "f1"] }));
    expect(on(log)).toEqual([["f1", false]]);
    // Its redo puts both back: the refresh, then its revert.
    log.push(rec(4, "r1", "owner", "A", { kind: "redo", redoes: "u1" }));
    expect(on(log)).toEqual([["f1", false]]);
    // An undo of the revert alone, then of that undo's redo.
    const two = [rec(1, "f1", REFRESH_AUTHOR, "B"), rec(2, "refresh-undo-x.a.f1", "owner", "A"), rec(3, "u1", "owner", "B", { kind: "undo", undoes: ["refresh-undo-x.a.f1"] }), rec(4, "r1", "owner", "A", { kind: "redo", redoes: "u1" }), rec(5, "u2", "owner", "B", { kind: "undo", undoes: ["r1"] })];
    expect(on(two.slice(0, 3))).toEqual([["f1", true]]);
    expect(on(two.slice(0, 4))).toEqual([["f1", false]]);
    expect(on(two)).toEqual([["f1", true]]);
  });

  test("a_merge_group_of_copies_its_undo_and_its_history_revert", () => {
    const merge = (rev: number, n: number, fp: string) => rec(rev, `m1-${n}`, "owner", fp, { kind: "merge", mergeId: "m1", from: "feature", origin: `f${n}` });
    const copies = { "m1-1": "f1" };
    // Only a copy of a refresh counts; the group is one unit.
    const log = [merge(1, 1, "B"), merge(2, 2, "X")];
    expect(on(log, copies)).toEqual([["m1-1", true]]);
    expect(on([...log, rec(3, "u1", "owner", "A", { kind: "undo", undoes: ["m1"] })], copies)).toEqual([["m1-1", false]]);
    const reverted = [...log, rec(3, "v1", "owner", "A", { kind: "revert", reverts: "m1" })];
    expect(on(reverted, copies)).toEqual([["m1-1", false]]);
    expect(on([...reverted, rec(4, "u2", "owner", "B", { kind: "undo", undoes: ["v1"] })], copies)).toEqual([["m1-1", true]]);
    // A cherry-pick copy of a refresh too; a copy not known as one is not.
    expect(on([rec(1, "p1", "owner", "B", { kind: "cherryPick", origin: "f1", from: "feature" })], { p1: "f1" })).toEqual([["p1", true]]);
    expect(on([rec(1, "p1", "owner", "B", { kind: "cherryPick", origin: "f1", from: "feature" })])).toEqual([]);
  });

  test("a_forged_or_foreign_revert_takes_nothing_back", () => {
    const log = [rec(1, "f1", REFRESH_AUTHOR, "B")];
    // An agent's record under the txId, a revert of another refresh, a revert of another asset's.
    expect(on([...log, rec(2, "refresh-undo-x.a.f1", "agent:e:s1", "A")])).toEqual([["f1", true]]);
    expect(on([...log, rec(2, "refresh-undo-x.a.f9", "owner", "A")])).toEqual([["f1", true]]);
    expect(on([...log, rec(2, "refresh-undo-x.b.f1", "owner", "A")])).toEqual([["f1", true]]);
  });

  test("a_revert_of_a_refresh_already_off_takes_nothing_back_nor_puts_it_back_undone", () => {
    // The refresh undone on its own stack, then a person's revert of it, then that revert undone: still off.
    const log = [rec(1, "f1", REFRESH_AUTHOR, "B"), rec(2, "u1", "test", "A", { kind: "undo", undoes: ["f1"] }), rec(3, "refresh-undo-x.a.f1", "owner", "A"), rec(4, "u2", "owner", "B", { kind: "undo", undoes: ["refresh-undo-x.a.f1"] })];
    expect(on(log)).toEqual([["f1", false]]);
  });

  test("a_copy_of_a_revert_or_of_an_undo_does_what_its_origin_did_by_root", () => {
    const pick = (rev: number, txId: string, fp: string, origin: string) => rec(rev, txId, "owner", fp, { kind: "cherryPick", origin, from: "feature" });
    const off = (asset?: string): OriginOf => ({ kind: "effects", effects: [{ root: "f1", on: false, ...(asset === undefined ? {} : { asset }) }] });
    const back: OriginOf = { kind: "effects", effects: [{ root: "f1", on: true }] };
    // A copy of f1 here, then a pick of a person's revert of f1 (of this asset): off; of another asset's: still on.
    const log = [pick(1, "p1", "B", "f1"), pick(2, "p2", "A", "v1")];
    expect(on(log, { p1: "f1", p2: off("a") })).toEqual([["p1", false]]);
    expect(on(log, { p1: "f1", p2: off("b") })).toEqual([["p1", true]]);
    // A pick of an undo of f1: off; a pick of its redo: on again; the person's undo of that pick: off.
    const undone = [pick(1, "p1", "B", "f1"), pick(2, "p2", "A", "u1"), pick(3, "p3", "B", "r1")];
    expect(on(undone.slice(0, 2), { p1: "f1", p2: off() })).toEqual([["p1", false]]);
    expect(on(undone, { p1: "f1", p2: off(), p3: back })).toEqual([["p1", true]]);
    expect(on([...undone, rec(4, "u9", "owner", "A", { kind: "undo", undoes: ["p3"] })], { p1: "f1", p2: off(), p3: back })).toEqual([["p1", false]]);
    // A merge copy of a revert, in a group: the group's undo puts the refresh back.
    const merged = [pick(1, "p1", "B", "f1"), rec(2, "m1-1", "owner", "A", { kind: "merge", mergeId: "m1", from: "feature", origin: "v1" }), rec(3, "u1", "owner", "B", { kind: "undo", undoes: ["m1"] })];
    expect(on(merged.slice(0, 2), { p1: "f1", "m1-1": off("a") })).toEqual([["p1", false]]);
    expect(on(merged, { p1: "f1", "m1-1": off("a") })).toEqual([["p1", true]]);
  });
});

describe("originEffect", () => {
  const registry = (records: Record<string, CommittedTx>, fail = new Set<string>()) => ({
    txGet: (_: string, id: string) => (fail.has(id) ? Effect.fail({ code: "IO_ERROR" } as never) : Effect.succeed((records[id] ?? null) as never)),
  });
  const copy = (rev: number, txId: string, origin: string) => rec(rev, txId, "owner", "B", { kind: "cherryPick", origin, from: "x" });

  test("a_copy_past_the_depth_or_a_failed_read_is_not_kept", async () => {
    const records: Record<string, CommittedTx> = { f1: rec(1, "f1", REFRESH_AUTHOR, "B") };
    for (let n = 1; n <= 7; n++) records[`c${n}`] = copy(n + 1, `c${n}`, n === 1 ? "f1" : `c${n - 1}`);
    const memo = new Map<string, OriginOf>();
    // Seven copies deep is past the depth: unknown, and nothing on its way kept as "not a refresh".
    expect(await Effect.runPromise(originEffect(registry(records), "p", "c7", memo))).toBeUndefined();
    expect(await Effect.runPromise(originEffect(registry(records), "p", "c3", memo))).toEqual({ kind: "refresh", root: { txId: "f1", branch: "main", rev: 1 } });
    // A read that failed is tried again.
    const fail = new Set(["f1"]);
    const memo2 = new Map<string, OriginOf>();
    expect(await Effect.runPromise(originEffect(registry(records, fail), "p", "c1", memo2))).toBeUndefined();
    fail.clear();
    expect((await Effect.runPromise(originEffect(registry(records, fail), "p", "c1", memo2)))?.kind).toBe("refresh");
  });

  test("a_revert_an_undo_and_a_redo_by_root", async () => {
    const records: Record<string, CommittedTx> = {
      f1: rec(1, "f1", REFRESH_AUTHOR, "B"),
      c1: copy(2, "c1", "f1"),
      "refresh-undo-x.a.c1": rec(3, "refresh-undo-x.a.c1", "owner", "A"),
      u1: rec(4, "u1", "test", "A", { kind: "undo", undoes: ["f1", "m9"] }),
      r1: rec(5, "r1", "test", "B", { kind: "redo", redoes: "u1" }),
      u2: rec(6, "u2", "owner", "B", { kind: "undo", undoes: ["refresh-undo-x.a.c1"] }),
    };
    const at = (id: string) => Effect.runPromise(originEffect(registry(records), "p", id, new Map()));
    expect(await at("refresh-undo-x.a.c1")).toEqual({ kind: "effects", effects: [{ root: "f1", asset: "a", on: false }] });
    // A merge group's id among an undo's units is no record here: it does nothing known.
    expect(await at("u1")).toEqual({ kind: "effects", effects: [{ root: "f1", on: false }] });
    expect(await at("r1")).toEqual({ kind: "effects", effects: [{ root: "f1", on: true }] });
    expect(await at("u2")).toEqual({ kind: "effects", effects: [{ root: "f1", asset: "a", on: true }] });
  });
});

const PERSON = { kind: "local", id: "owner", scopes: ["project.write"], projects: "*", branches: "*", human: true } as never;
const deps = (s: S) => ({ ...s.deps, vetted: s.vetted, declined: s.declined, auto: s.auto });
const holder = (s: Pick<S, "pid">, txId: string, branch = "main") => holderOf(s.pid, branch, txId);

/** `fin asset refresh <asset> --undo` on `branch`: the dry run, then the real call binding what it showed; the refresh it undid. */
async function revert(s: S, asset = s.asset, branch = "main"): Promise<string> {
  const req = { projectId: s.pid, branch, asset, action: "undo" as const, author: "owner" };
  const dry = await Effect.runPromise(mediaRefresh(deps(s), PERSON, undefined, { ...req, dryRun: true }));
  const shown = dry.assets[0]!;
  await Effect.runPromise(mediaRefresh(deps(s), PERSON, undefined, { ...req, expect: [{ asset, fingerprint: shown.fingerprint, refreshTxId: shown.refreshUndone!.refreshTxId }] }));
  return shown.refreshUndone!.refreshTxId;
}

type Fp = "A" | "B" | "C";
type Step = "F1" | "F2" | "stackUndo" | "stackRedo" | "revert" | "undo" | "redo" | "cp" | "undoTo" | "restart";

/** One project and its media cache, with an entry of each content the asset has had. */
async function world() {
  const s = await setup();
  const fp: Partial<Record<Fp, string>> = { A: (await s.read()).fingerprint };
  const txs: Record<string, string> = {};
  const keys = new Map<string, string>();
  let cache = await MediaCache.open(s.serverData);
  s.useCache(cache);
  let n = 0;
  const entry = async (f: string) => {
    const out = join(s.base, `job-${++n}`);
    mkdirSync(out);
    const key = writeEntry(out, f, { "p.bin": f });
    await cache.commit(out, key, []);
    keys.set(f, key);
  };
  await entry(fp.A!);
  const refresh = async (name: "F1" | "F2", seconds: number, to: Fp) => {
    s.rewrite({ seconds });
    const [r] = await s.consider();
    if (r === undefined || !("refreshed" in r)) throw new Error(`expected a refresh, got ${JSON.stringify(r)}`);
    txs[name] = r.refreshed.txId;
    fp[to] = r.refreshed.fingerprint;
    await entry(r.refreshed.fingerprint);
  };
  const step = async (st: Step) => {
    const id = `${st}-${++n}`;
    if (st === "F1") await refresh("F1", 5, "B");
    else if (st === "F2") await refresh("F2", 6, "C");
    else if (st === "stackUndo" || st === "stackRedo") await s.history(st === "stackUndo" ? "undo" : "redo", { txId: id, author: "test", stack: REFRESH_AUTHOR });
    else if (st === "revert") await revert(s);
    else if (st === "undo" || st === "redo") await s.history(st, { txId: id, author: "owner" });
    else if (st === "undoTo") await s.history("undo", { txId: id, author: "owner", to: "c0" });
    else if (st === "cp") await s.engine.checkpoint(JSON.stringify({ txId: id, author: "owner", branch: "main", name: "c0" }));
    else {
      await cache.close();
      s.restart();
      cache = await MediaCache.open(s.serverData);
      s.useCache(cache);
    }
  };
  /** The asset at `at`, the vetted row with it, `declined` declined, and each content's pins (`pins`: content → refreshes). */
  const check = async (at: Fp, declined: Fp[], pins: Partial<Record<Fp, string[]>>) => {
    const name = (f: string) => (Object.entries(fp).find(([, v]) => v === f)?.[0] ?? f) as Fp;
    expect(name((await s.read()).fingerprint)).toBe(at);
    expect(name(s.vetted.get(s.pid, s.asset)!.fingerprint)).toBe(at);
    expect(s.declined.list(s.pid, s.asset).map(name).sort()).toEqual([...declined].sort());
    for (const f of ["A", "B", "C"] as const) if (fp[f] !== undefined) expect([f, await cache.pinsOf(keys.get(fp[f]!)!)]).toEqual([f, (pins[f] ?? []).map((r) => holder(s, txs[r]!))]);
  };
  return { s, step, check, txs, close: () => cache.close() };
}

interface Sequence {
  readonly name: string;
  readonly steps: ReadonlyArray<Step>;
  readonly at: Fp;
  readonly declined: Fp[];
  readonly pins: Partial<Record<Fp, string[]>>;
  /** Where else a restart goes (an index into `steps`), besides before the last step. */
  readonly restarts?: ReadonlyArray<number>;
}

const SEQUENCES: ReadonlyArray<Sequence> = [
  { name: "undo", steps: ["F1", "stackUndo"], at: "A", declined: ["B"], pins: {} },
  { name: "undo_redo", steps: ["F1", "stackUndo", "stackRedo"], at: "B", declined: ["B"], pins: { A: ["F1"] } },
  { name: "undo_redo_undo", steps: ["F1", "stackUndo", "stackRedo", "stackUndo"], at: "A", declined: ["B"], pins: {} },
  { name: "two_refreshes_one_undone", steps: ["F1", "F2", "stackUndo"], at: "B", declined: ["C"], pins: { A: ["F1"] } },
  { name: "two_refreshes_both_undone", steps: ["F1", "F2", "stackUndo", "stackUndo"], at: "A", declined: ["B", "C"], pins: {} },
  { name: "two_undone_one_redone", steps: ["F1", "F2", "stackUndo", "stackUndo", "stackRedo"], at: "B", declined: ["B", "C"], pins: { A: ["F1"] } },
  { name: "revert", steps: ["F1", "revert"], at: "A", declined: ["B"], pins: {} },
  { name: "revert_undo", steps: ["F1", "revert", "undo"], at: "B", declined: ["B"], pins: { A: ["F1"] } },
  { name: "revert_undo_redo", steps: ["F1", "revert", "undo", "redo"], at: "A", declined: ["B"], pins: {} },
  { name: "revert_undo_redo_undo", steps: ["F1", "revert", "undo", "redo", "undo"], at: "B", declined: ["B"], pins: { A: ["F1"] } },
  { name: "revert_undo_revert", steps: ["F1", "revert", "undo", "revert"], at: "A", declined: ["B"], pins: {} },
  { name: "two_reverts", steps: ["F1", "F2", "revert", "revert"], at: "A", declined: ["B", "C"], pins: {} },
  { name: "stack_undo_then_revert", steps: ["F1", "F2", "stackUndo", "revert"], at: "A", declined: ["B", "C"], pins: {} },
  // (c): `fin undo --to` over two reverts of one asset, then its redo.
  { name: "undo_to_over_two_reverts", steps: ["F1", "F2", "cp", "revert", "revert", "undoTo"], at: "C", declined: ["B", "C"], pins: { A: ["F1"], B: ["F2"] } },
  { name: "undo_to_over_two_reverts_and_its_redo", steps: ["F1", "F2", "cp", "revert", "revert", "undoTo", "redo"], at: "A", declined: ["B", "C"], pins: {} },
  // (a): F1, F2, two reverts; after a restart the person's undo of the R1 revert, `--undo` again, `fin undo --to` over R1′ and R2.
  { name: "undo_to_after_a_restart", steps: ["F1", "F2", "cp", "revert", "revert", "undo", "revert", "undoTo"], at: "C", declined: ["B", "C"], pins: { A: ["F1"], B: ["F2"] }, restarts: [5] },
];

describe("the aftermath follows the log", () => {
  for (const q of SEQUENCES) {
    const runs: Array<[string, ReadonlyArray<number>]> = [["in_one_run", []], ["across_a_restart", [q.steps.length - 1]], ...(q.restarts ?? []).map((i): [string, number[]] => [`restarted_before_step_${i}`, [i]])];
    for (const [how, at] of runs) {
      test(`${q.name}_${how}`, async () => {
        const w = await world();
        try {
          for (const [i, st] of q.steps.entries()) {
            if (at.includes(i)) await w.step("restart");
            await w.step(st);
          }
          await w.check(q.at, q.declined, q.pins);
        } finally {
          await w.close();
        }
      }, 120_000);
    }
  }

  test("a_persons_update_to_a_file_no_one_vetted_is_not_vetted", async () => {
    const w = await world();
    try {
      await w.step("F1");
      // The person's own `asset.update` to the file as it is now, which no probe of theirs vetted.
      w.s.rewrite({ seconds: 7 });
      const p = JSON.parse(await probe(w.s.clip)) as Record<string, unknown>;
      const { kind, location } = (await w.s.read()) as unknown as Record<string, unknown>;
      const head = await w.s.snapshot();
      await w.s.told(JSON.parse(await w.s.engine.commit(tx("t-person", head.rev, [{ op: "asset.update", id: w.s.asset, kind, location, fingerprint: p.fingerprint, duration: p.duration, video: p.video, audio: p.audio }]))));
      expect((await w.s.read()).fingerprint).toBe(p.fingerprint);
      // The row stays on the refreshed file; nothing declined; the refresh still pinned.
      expect(w.s.vetted.get(w.s.pid, w.s.asset)).toMatchObject({ how: "refresh", by: "system" });
      expect(w.s.vetted.get(w.s.pid, w.s.asset)?.fingerprint).not.toBe(p.fingerprint);
      expect(w.s.declined.list(w.s.pid, w.s.asset)).toEqual([]);
      expect(w.s.after.holds(w.s.pid, w.txs.F1!, "main")).toBe(true);
    } finally {
      await w.close();
    }
  }, 120_000);
});

/** A branch `name` made from main. */
const branch = async (s: S, name: string) => (JSON.parse(await s.engine.branchCreate(JSON.stringify({ txId: `b-${name}`, author: "owner", name, from: "main" }))) as { branchInfo: { id: string } }).branchInfo.id;

/** The clip of `on` rewritten `seconds` long and refreshed on its own on `branchId`. */
async function refreshed(on: { read: (b?: string) => Promise<{ fingerprint: string }>; rewrite: (f: { seconds: number }) => void; consider: (b?: string) => Promise<unknown[]> }, seconds: number, branchId = "main") {
  const was = (await on.read(branchId)).fingerprint;
  on.rewrite({ seconds });
  const [r] = (await on.consider(branchId)) as Array<{ refreshed?: { txId: string; fingerprint: string } }>;
  if (r?.refreshed === undefined) throw new Error(`expected a refresh, got ${JSON.stringify(r)}`);
  return { was, txId: r.refreshed.txId, to: r.refreshed.fingerprint };
}

/** The txId of the head record of `branchId`. */
const lastTxId = async (s: S, branchId: string) => (JSON.parse(await s.engine.log(branchId, undefined, 1)) as { records: CommittedTx[] }).records[0]!.tx.txId;

/** A media cache entry of each of `fps`; `pinsOf` reads one's pins. */
async function entries(s: S, fps: ReadonlyArray<string>) {
  const cache = await MediaCache.open(s.serverData);
  s.useCache(cache);
  const keys = new Map<string, string>();
  for (const [i, f] of fps.entries()) {
    const out = join(s.base, `entries-${i}-${Date.now()}`);
    mkdirSync(out, { recursive: true });
    const key = writeEntry(out, f, { "p.bin": f });
    await cache.commit(out, key, []);
    keys.set(f, key);
  }
  return { cache, pinsOf: (f: string) => cache.pinsOf(keys.get(f)!), close: () => cache.close() };
}

describe("merges, drops and long logs", () => {
  // (b): `fin undo --to` over a revert of asset a and a merge that brought a refresh of asset b in.
  test("undo_to_over_a_revert_and_a_merge_that_brought_a_refresh_in_across_a_restart", async () => {
    const s = await setup();
    const b = await s.second();
    const a0 = (await s.read()).fingerprint;
    const b0 = (await b.read()).fingerprint;
    const feature = await branch(s, "feature");
    const c = await entries(s, [a0, b0]);
    let cache = c;
    try {
      // b refreshed on the feature branch; a on main.
      const rb = await refreshed(b, 5, feature);
      const ra = await refreshed(s, 5);
      await s.engine.checkpoint(JSON.stringify({ txId: "cp-c0", author: "owner", branch: "main", name: "c0" }));
      // The merge brings b's refresh into main (a copy of it there), then a's revert.
      const merged = JSON.parse(await s.engine.merge(JSON.stringify({ txId: "m-feature", author: "owner", from: feature, into: "main" }))) as { committed: CommittedTx[] };
      for (const x of merged.committed) await s.told(x);
      const copy = merged.committed.find((x) => x.tx.ops.some((o) => (o as { id?: string }).id === b.asset))!.tx.txId;
      expect((await b.read()).fingerprint).toBe(rb.to);
      expect((await c.pinsOf(b0)).sort()).toEqual([holder(s, rb.txId, feature), holder(s, copy)].sort());
      // `--undo` of b on main finds the copy (the refresh on main), not dry-run here only.
      const dry = await Effect.runPromise(mediaRefresh(deps(s), PERSON, undefined, { projectId: s.pid, branch: "main", asset: b.asset, action: "undo", dryRun: true }));
      expect(dry.assets[0]?.refreshUndone?.refreshTxId).toBe(copy);
      expect(await revert(s)).toBe(ra.txId);
      expect(s.declined.list(s.pid, s.asset)).toEqual([ra.to]);
      // A new server run, then `fin undo --to c0`: the revert and the merge taken back in one record.
      await c.close();
      s.restart();
      cache = await entries(s, [a0, b0]);
      const u = await s.history("undo", { txId: "u1", author: "owner", to: "c0" });
      expect(u.committed.map((x) => (x.link as { undoes?: unknown[] } | undefined)?.undoes?.length)).toEqual([2]);
      expect([(await s.read()).fingerprint, (await b.read()).fingerprint]).toEqual([ra.to, b0]);
      // a: its refresh in effect again, the row on it, its old content pinned; still declined from the revert.
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(ra.to);
      expect(await cache.pinsOf(a0)).toEqual([holder(s, ra.txId)]);
      expect(s.declined.list(s.pid, s.asset)).toEqual([ra.to]);
      // b: the merge's copy of the refresh taken back on main: its refreshed file declined, the row back.
      expect(s.declined.list(s.pid, b.asset)).toEqual([rb.to]);
      expect(s.vetted.get(s.pid, b.asset)?.fingerprint).toBe(b0);
      expect(await cache.pinsOf(b0)).toEqual([]);
      // Its redo: the merge and the revert again; the rows follow, declines stay.
      await s.history("redo", { txId: "w1", author: "owner" });
      expect([(await s.read()).fingerprint, (await b.read()).fingerprint]).toEqual([a0, rb.to]);
      expect([s.vetted.get(s.pid, s.asset)?.fingerprint, s.vetted.get(s.pid, b.asset)?.fingerprint]).toEqual([a0, rb.to]);
      expect(await cache.pinsOf(b0)).toEqual([holder(s, copy)]);
      expect(await cache.pinsOf(a0)).toEqual([]);
      expect([s.declined.list(s.pid, s.asset), s.declined.list(s.pid, b.asset)]).toEqual([[ra.to], [rb.to]]);
    } finally {
      await cache.close();
    }
  }, 120_000);

  // (e): a review's `history.drop` of a refresh frees its pin; an undrop pins it again.
  test("a_drop_of_a_refresh_frees_its_pin", async () => {
    const s = await setup();
    const a0 = (await s.read()).fingerprint;
    const feature = await branch(s, "feature");
    const c = await entries(s, [a0]);
    try {
      const r = await refreshed(s, 5, feature);
      expect(await c.pinsOf(a0)).toEqual([holder(s, r.txId, feature)]);
      const drop = async (txId: string, req: Record<string, unknown>) => s.told(JSON.parse(await s.engine.drop(JSON.stringify({ txId, author: "owner", from: feature, into: "main", ...req }))) as CommittedTx);
      await drop("d1", { drops: [r.txId] });
      expect(await c.pinsOf(a0)).toEqual([]);
      expect(s.after.holds(s.pid, r.txId)).toBe(false);
      // Not undone: nothing declined, the refresh still on its branch.
      expect(s.declined.list(s.pid, s.asset)).toEqual([]);
      expect((await s.read(feature)).fingerprint).toBe(r.to);
      await drop("d2", { undrops: [r.txId] });
      await s.after.settle();
      expect(await c.pinsOf(a0)).toEqual([holder(s, r.txId, feature)]);
    } finally {
      await c.close();
    }
  }, 120_000);

  // Review 4, must-fix 1: a copy's old content is whatever its branch held, maybe a person's file
  // no one vetted. The engine refuses the sequence that would get there (a pick over the person's
  // edit since the fork); the aftermath does not count on that.
  test("the_pick_of_a_refresh_over_a_persons_edit_since_the_fork_is_refused", async () => {
    const s = await setup();
    const feature = await branch(s, "feature");
    s.rewrite({ seconds: 7 });
    const p = JSON.parse(await probe(s.clip)) as Record<string, unknown>;
    const { kind, location } = (await s.read()) as unknown as Record<string, unknown>;
    await s.told(JSON.parse(await s.engine.commit(tx("t-person", (await s.snapshot()).rev, [{ op: "asset.update", id: s.asset, kind, location, fingerprint: p.fingerprint, duration: p.duration, video: p.video, audio: p.audio }]))));
    const r = await refreshed(s, 5, feature);
    await expect(s.engine.cherryPick(JSON.stringify({ txId: "pick1", author: "owner", origin: r.txId, into: "main" }))).rejects.toMatchObject({ code: "CONFLICT" });
  }, 60_000);

  for (const how of ["fin_undo", "refresh_undo"] as const) {
    test(`a_persons_file_is_not_vetted_through_a_copy_of_a_refresh_${how}`, async () => {
      // main: the asset added (A), a person's update to Y; C, a pick of R (feature's refresh A → Z) moving it Y → Z; then the person's undo of C, or `--undo` of it.
      const upd = (rev: number, txId: string, author: string, fp: string, branch = "main", link?: CommittedTx["link"]) => ({ ...rec(rev, txId, author, fp, link), tx: { txId, author, branch, ops: [{ op: "asset.update", id: "a", fingerprint: fp }] } }) as unknown as CommittedTx;
      const add = { rev: 1, tx: { txId: "t-add", author: "owner", branch: "main", ops: [{ op: "asset.add", id: "$a", fingerprint: "A" }] }, bindings: { $a: "a" }, diff: { changes: [] } } as unknown as CommittedTx;
      const back = how === "fin_undo" ? upd(4, "u1", "owner", "Y", "main", { kind: "undo", undoes: ["c1"] }) : upd(4, "refresh-undo-x.a.c1", "owner", "Y");
      const log = [add, upd(2, "t-person", "owner", "Y"), upd(3, "c1", "owner", "Z", "main", { kind: "cherryPick", origin: "r1", from: "feature" }), back];
      const records: Record<string, CommittedTx> = { r1: upd(3, "r1", REFRESH_AUTHOR, "Z", "feature") };
      const fp = (branch: string, rev: number) => (branch === "feature" ? "A" : (["A", "A", "Y", "Z", "Y"][rev] ?? "Y"));
      const registry = {
        snapshot: () => Effect.succeed({ rev: 4, project: { assets: { a: { fingerprint: "Y" } } } }),
        snapshotAt: (_p: string, b: string, rev: number) => Effect.succeed({ rev, project: { assets: { a: { fingerprint: fp(b, rev) } } } }),
        assetLog: () => Effect.succeed({ head: 4, records: log }),
        txGet: (_p: string, id: string) => Effect.succeed(records[id] ?? null),
      } as unknown as AftermathRegistry;
      const followed: unknown[] = [];
      const row = { fingerprint: "Z", how: "refresh", by: "system" };
      const after = new RefreshAftermath({ cache: () => undefined, registry: () => registry, declined: { add: () => undefined, list: () => [] }, vetted: { get: () => row as never, followed: (...x: unknown[]) => void followed.push(x) }, log: () => undefined });
      after.committed("p", back);
      await after.settle();
      // The row stays on Z: Y is no refresh's old content (R moved from A).
      expect(followed).toEqual([]);
      // Where the copy's old content is its root's own (A), an undo of it brings the row back to A.
      log[1] = upd(2, "t-person", "owner", "A");
      const fpA = { ...registry, snapshot: () => Effect.succeed({ rev: 4, project: { assets: { a: { fingerprint: "A" } } } }), snapshotAt: (_p: string, _b: string, rev: number) => Effect.succeed({ rev, project: { assets: { a: { fingerprint: rev === 3 ? "Z" : "A" } } } }) } as unknown as AftermathRegistry;
      const after2 = new RefreshAftermath({ cache: () => undefined, registry: () => fpA, declined: { add: () => undefined, list: () => [] }, vetted: { get: () => row as never, followed: (...x: unknown[]) => void followed.push(x) }, log: () => undefined });
      after2.committed("p", back);
      await after2.settle();
      expect(followed).toEqual([["p", "a", "Z", "A"]]);
    });
  }

  test("a_copy_of_a_copy_of_a_refresh_is_one_and_a_pick_of_its_revert_takes_it_back", async () => {
    const s = await setup();
    const a0 = (await s.read()).fingerprint;
    const feature = await branch(s, "feature");
    const side = await branch(s, "side");
    const c = await entries(s, [a0]);
    try {
      // R on feature, merged to main (C), and C picked onto side (P: a copy of a copy, read by txGet).
      const r = await refreshed(s, 5, feature);
      const merged = JSON.parse(await s.engine.merge(JSON.stringify({ txId: "m1", author: "owner", from: feature, into: "main" }))) as { committed: CommittedTx[] };
      for (const x of merged.committed) await s.told(x);
      const copy = merged.committed.find((x) => x.tx.ops.some((o) => (o as { id?: string }).id === s.asset))!.tx.txId;
      const pick = async (txId: string, origin: string) => {
        const done = JSON.parse(await s.engine.cherryPick(JSON.stringify({ txId, author: "owner", origin, into: side }))) as { committed: CommittedTx[] };
        for (const x of done.committed) await s.told(x);
        return done.committed[0]!.tx.txId;
      };
      const p = await pick("pk1", copy);
      expect((await s.read(side)).fingerprint).toBe(r.to);
      expect(s.after.holds(s.pid, p, side)).toBe(true);
      expect((await c.pinsOf(a0)).sort()).toEqual([holder(s, r.txId, feature), holder(s, copy), holder(s, p, side)].sort());
      // A person's `--undo` of C on main, picked onto side: P taken back there too.
      expect(await revert(s)).toBe(copy);
      await pick("pk2", await lastTxId(s, "main"));
      expect((await s.read(side)).fingerprint).toBe(a0);
      expect(s.after.holds(s.pid, p, side)).toBe(false);
      expect(await c.pinsOf(a0)).toEqual([holder(s, r.txId, feature)]);
      // After a restart, the same from the log alone; the person's undo of that pick on side puts P back.
      await c.close();
      s.restart();
      const c2 = await entries(s, [a0]);
      try {
        await s.history("undo", { txId: "u-side", author: "owner", branch: side });
        expect((await s.read(side)).fingerprint).toBe(r.to);
        expect(s.after.holds(s.pid, p, side)).toBe(true);
        expect(await c2.pinsOf(a0)).toEqual([holder(s, p, side)]);
      } finally {
        await c2.close();
      }
    } finally {
      await c.close().catch(() => undefined);
    }
  }, 120_000);

  test("a_pick_of_an_undo_of_a_refresh_takes_its_copy_back", async () => {
    const s = await setup();
    const a0 = (await s.read()).fingerprint;
    const feature = await branch(s, "feature");
    const c = await entries(s, [a0]);
    try {
      const r = await refreshed(s, 5, feature);
      const pick = async (txId: string, origin: string) => {
        const done = JSON.parse(await s.engine.cherryPick(JSON.stringify({ txId, author: "owner", origin, into: "main" }))) as { committed: CommittedTx[] };
        for (const x of done.committed) await s.told(x);
        return done.committed[0]!.tx.txId;
      };
      const p = await pick("pk1", r.txId);
      expect(s.after.holds(s.pid, p, "main")).toBe(true);
      // R undone on its own stack on feature, and that undo picked onto main.
      await s.history("undo", { txId: "u-feat", author: "test", stack: REFRESH_AUTHOR, branch: feature });
      expect(s.after.holds(s.pid, r.txId, feature)).toBe(false);
      await pick("pk2", "u-feat");
      expect((await s.read()).fingerprint).toBe(a0);
      expect(s.after.holds(s.pid, p, "main")).toBe(false);
      expect(await c.pinsOf(a0)).toEqual([]);
      expect(s.declined.list(s.pid, s.asset)).toEqual([r.to]);
    } finally {
      await c.close();
    }
  }, 120_000);

  // Review 6, item 1: a copy of what puts an asset back (an undo of its removal) names its id
  // itself and is no `asset.add`: the read goes on to the asset's own, so a refresh below it
  // stays in effect, pinned, and `--undo` finds it.
  test("a_merged_undo_of_a_removal_is_no_add_and_the_refresh_below_it_stays_in_effect", async () => {
    const s = await setup();
    const a0 = (await s.read()).fingerprint;
    const c = await entries(s, [a0]);
    try {
      const r = await refreshed(s, 5);
      const feature = await branch(s, "feature");
      // The asset's items go first (an asset in use cannot be removed), then the asset.
      const snap = (await s.snapshot(feature)) as unknown as { rev: number; project: { timelines: Array<{ tracks: Array<{ items: Array<{ id: string }> }> }> } };
      const items = snap.project.timelines.flatMap((t) => t.tracks.flatMap((tr) => tr.items.map((i) => i.id)));
      const ops = [...items.map((id) => ({ op: "item.delete", item: id, mode: "lift" })), { op: "asset.remove", id: s.asset }];
      const rm = { ...(JSON.parse(tx("t-rm", snap.rev, ops)) as object), branch: feature };
      await s.told(JSON.parse(await s.engine.commit(JSON.stringify(rm))) as CommittedTx);
      await s.history("undo", { txId: "u-rm", author: "test", branch: feature });
      const merged = JSON.parse(await s.engine.merge(JSON.stringify({ txId: "m-rm", author: "owner", from: feature, into: "main" }))) as { committed: CommittedTx[] };
      expect(merged.committed.map((x) => x.link?.kind)).toEqual(["merge", "merge"]);
      for (const x of merged.committed) await s.told(x);
      expect((await s.read()).fingerprint).toBe(r.to);
      expect(s.after.holds(s.pid, r.txId, "main")).toBe(true);
      // (And on the feature branch, where the undo put the asset back over the refresh it inherits.)
      expect((await c.pinsOf(a0)).sort()).toEqual([holder(s, r.txId), holder(s, r.txId, feature)].sort());
      expect(await revert(s)).toBe(r.txId);
      expect((await s.read()).fingerprint).toBe(r.was);
    } finally {
      await c.close();
    }
  }, 120_000);

  test("an_add_with_a_literal_id_in_a_copy_is_no_add", async () => {
    // The asset's own add (a placeholder bound), its refresh, then copies that put it back: a
    // merge's of an undo of a removal, a pick's of a redo, a merge's of a `history.revert`.
    const add = { rev: 1, tx: { txId: "t-add", author: "owner", branch: "main", ops: [{ op: "asset.add", id: "$a", fingerprint: "A" }] }, bindings: { $a: "a" }, diff: { changes: [] } } as unknown as CommittedTx;
    const back = (rev: number, txId: string, link: CommittedTx["link"]) => ({ rev, tx: { txId, author: "owner", branch: "main", ops: [{ op: "asset.add", id: "a", fingerprint: "B" }] }, bindings: {}, diff: { changes: [] }, link }) as unknown as CommittedTx;
    const log = [add, rec(2, "f1", REFRESH_AUTHOR, "B"), back(3, "m1-1", { kind: "merge", mergeId: "m1", from: "x", origin: "u-x" }), back(4, "p1", { kind: "cherryPick", from: "x", origin: "r-x" }), back(5, "m2-1", { kind: "merge", mergeId: "m2", from: "x", origin: "rv-x" })];
    const registry = { assetLog: () => Effect.succeed({ head: 5, records: log }), txGet: () => Effect.succeed(null) } as never;
    const read = await Effect.runPromise(readChains(registry, "p", "main", undefined, ["a"]));
    expect(read.complete && read.chains.get("a")?.map((x) => [x.txId, x.inEffect])).toEqual([["f1", true]]);
  });

  // Review 4, must-fix 2: a copy's txId holds its merge id (`--idem-key` lets it be any string).
  test("a_copy_whose_merge_id_holds_a_dot_is_pinned", async () => {
    const s = await setup();
    const a0 = (await s.read()).fingerprint;
    const feature = await branch(s, "feature");
    const c = await entries(s, [a0]);
    try {
      const r = await refreshed(s, 5, feature);
      const merged = JSON.parse(await s.engine.merge(JSON.stringify({ txId: "review.1", author: "owner", from: feature, into: "main" }))) as { committed: CommittedTx[] };
      for (const x of merged.committed) await s.told(x);
      const copy = merged.committed.find((x) => x.tx.ops.some((o) => (o as { id?: string }).id === s.asset))!.tx.txId;
      expect(copy).toContain(".");
      expect((await c.pinsOf(a0)).sort()).toEqual([holder(s, r.txId, feature), holder(s, copy)].sort());
      expect(s.after.holds(s.pid, copy, "main")).toBe(true);
      expect(s.logs.filter((l) => l.includes("not kept"))).toEqual([]);
    } finally {
      await c.close();
    }
  }, 120_000);

  // Review 5, must-fix 1: the cache and the aftermath are one per server, and a copy's txId is the
  // caller's request txId and a number, so two projects merging with the same idem key make copies
  // of one txId; each keeps its own pin, and an undo in one leaves the other's.
  test("two_projects_whose_copies_share_a_txid_keep_their_own_pins", async () => {
    const [s1, s2] = [await setup(), await setup()];
    const a0 = (await s1.read()).fingerprint;
    expect((await s2.read()).fingerprint).toBe(a0);
    const byPid = new Map([s1, s2].map((s) => [s.pid, s.engine] as const));
    const on = <A>(p: string, f: (e: S["engine"]) => Promise<string | null>) => Effect.tryPromise({ try: async () => JSON.parse((await f(byPid.get(p)!)) ?? "null") as A, catch: toFinError });
    const registry = {
      snapshot: (p: string, b: string) => on(p, (e) => e.snapshot(b)),
      snapshotAt: (p: string, b: string, rev: number) => on(p, (e) => e.snapshotAt(b, rev)),
      assetLog: (p: string, b: string, a: string, before: number | undefined, limit: number) => on(p, (e) => e.logOfAsset(b, a, before, limit)),
      txGet: (p: string, txId: string) => on(p, (e) => e.txGet(txId)),
    } as unknown as AftermathRegistry;
    const c = await entries(s1, [a0]);
    // Only the server's one aftermath pins in it (not the harness's own of each project).
    s1.useCache(undefined as never);
    const after = new RefreshAftermath({ cache: () => c.cache, registry: () => registry, log: () => undefined });
    try {
      const copies: string[] = [];
      for (const s of [s1, s2]) {
        const feature = await branch(s, "feature");
        await refreshed(s, 5, feature);
        const merged = JSON.parse(await s.engine.merge(JSON.stringify({ txId: "merge-feature", author: "owner", from: feature, into: "main" }))) as { committed: CommittedTx[] };
        for (const x of merged.committed) after.committed(s.pid, x);
        await after.settle(s.pid);
        copies.push(merged.committed.find((x) => x.tx.ops.some((o) => (o as { id?: string }).id === s.asset))!.tx.txId);
      }
      const [copy] = copies;
      expect(copies[1]).toBe(copy);
      const [h1, h2] = [holderOf(s1.pid, "main", copy!), holderOf(s2.pid, "main", copy!)];
      expect(h1).not.toBe(h2);
      expect((await c.pinsOf(a0)).sort()).toEqual([h1, h2].sort());
      expect([after.holds(s1.pid, copy!, "main"), after.holds(s2.pid, copy!, "main")]).toEqual([true, true]);
      // The merge undone in the second project: its pin goes, the first's stays.
      const u = JSON.parse(await s2.engine.undo(JSON.stringify({ txId: "u-merge", author: "owner", branch: "main" }))) as { committed: CommittedTx[] };
      for (const x of u.committed) after.committed(s2.pid, x);
      await after.settle();
      expect((await s2.read()).fingerprint).toBe(a0);
      expect(await c.pinsOf(a0)).toEqual([h1]);
      expect([after.holds(s1.pid, copy!, "main"), after.holds(s2.pid, copy!, "main")]).toEqual([true, false]);
    } finally {
      await c.close();
    }
  }, 120_000);

  test("a_pin_a_cache_refused_is_not_held", async () => {
    const s = await setup();
    const released: string[] = [];
    const refusing = { pinFingerprint: () => Promise.reject(new Error("no such holder")), release: async (h: string) => void released.push(h) };
    s.useCache(refusing as never);
    const r = await refreshed(s, 5);
    expect(s.after.holds(s.pid, r.txId)).toBe(false);
    expect([...new Set(released)]).toEqual([holder(s, r.txId)]);
    expect(s.logs).toContainEqual(expect.stringContaining("were not kept for an undo"));
  }, 60_000);

  // Review 5, must-fix 2: only the gap `check_contiguous` reports (`seq`, `found`, no `reason`) is a
  // log not read; any other `DB_ERROR` (SQLite, decode, `DISCONNECTED`, no snapshot) is the
  // server's error, not "nothing to undo".
  // What a failed read rejects with: a `FinError` (an `Error`, review 6 item 2: its code is logged too).
  const GAP = new FinError({ code: "DB_ERROR", message: 'branch "main" has no record at seq 9, which its lineage needs', details: { branch: "main", seq: 9, found: null } });
  const NOT_GAPS = [
    new FinError({ code: "DB_ERROR", message: "database is locked", details: {} }),
    new FinError({ code: "DB_ERROR", message: "the store's connection was lost", details: { reason: "DISCONNECTED" } }),
    new FinError({ code: "DB_ERROR", message: 'branch "main" has no snapshot at or below seq 9', details: { reason: "noSnapshot", branch: "main", seq: 9 } }),
  ];
  const failing = (e: unknown) =>
    ({
      snapshot: () => Effect.succeed({ rev: 1e6, project: { assets: { a: { fingerprint: "fp0" } } } }),
      snapshotAt: () => Effect.succeed({ rev: 1, project: { assets: { a: { fingerprint: "fpX" } } } }),
      assetLog: () => Effect.fail(e),
      txGet: () => Effect.succeed(null),
    }) as unknown as AftermathRegistry;
  const aftermathOver = (registry: AftermathRegistry, logs: string[], added: unknown[]) =>
    new RefreshAftermath({ cache: () => undefined, registry: () => registry, declined: { add: (...x: unknown[]) => added.push(x), list: () => [] }, vetted: { get: () => undefined, followed: () => undefined }, log: (m) => logs.push(m) });

  test("a_log_with_a_gap_is_left_as_it_is", async () => {
    const logs: string[] = [];
    const added: unknown[] = [];
    expect(await Effect.runPromise(readChains(failing(GAP) as never, "p", "main", undefined, ["a"]))).toEqual({ complete: false, why: "gap" });
    const after = aftermathOver(failing(GAP), logs, added);
    after.committed("p", rec(1e6, "t-now", "owner", "fp0"));
    await after.settle();
    expect(logs).toEqual([expect.stringContaining("its log has a gap")]);
    expect(added).toEqual([]);
  });

  test("a_db_error_that_is_no_gap_is_the_servers_error", async () => {
    for (const e of NOT_GAPS) {
      expect(await Effect.runPromise(Effect.flip(readChains(failing(e) as never, "p", "main", undefined, ["a"])))).toEqual(e);
      const logs: string[] = [];
      const added: unknown[] = [];
      const after = aftermathOver(failing(e), logs, added);
      after.committed("p", rec(1e6, "t-now", "owner", "fp0"));
      await after.settle();
      expect(logs).toEqual([`media: a refresh's aftermath was not reconciled on branch main: DB_ERROR: ${e.message}`]);
      expect(added).toEqual([]);
    }
  });

  test("a_long_log_reads_only_the_assets_records_and_undo_finds_its_refresh", async () => {
    // Pages of other records since the asset was added (a run of 16500 took the old reader's cap of
    // 64 pages and answered nothingToUndo; it passes here too, in about 200 s): none of them is read.
    const s = await setup();
    const head = await s.snapshot();
    const track = (head as unknown as { project: { timelines: Array<{ tracks: Array<{ id: string }> }> } }).project.timelines[0]!.tracks[0]!.id;
    let rev = head.rev;
    for (let n = 0; n < 600; n++) await s.engine.commit(tx(`t-mute-${n}`, rev++, [{ op: "track.set", track, path: "mute", value: n % 2 === 0 }]));
    let read = 0;
    const count = <A extends unknown[]>(f: (...a: A) => Effect.Effect<unknown, unknown>) => (...a: A) => f(...a).pipe(Effect.tap((l) => Effect.sync(() => (read += (l as { records: unknown[] }).records.length))));
    // Both readers: `--undo`'s (the registry's) and the aftermath's.
    for (const r0 of [s.deps.registry, s.aftermathRegistry] as unknown as Array<Record<"assetLog" | "historyLog", (...a: unknown[]) => Effect.Effect<unknown, unknown>>>) {
      r0.assetLog = count(r0.assetLog);
      r0.historyLog = count(r0.historyLog);
    }
    const r = await refreshed(s, 5);
    expect(s.after.holds(s.pid, r.txId, "main")).toBe(true);
    expect(await revert(s)).toBe(r.txId);
    expect((await s.read()).fingerprint).toBe(r.was);
    expect(s.declined.list(s.pid, s.asset)).toEqual([r.to]);
    expect(s.logs.filter((l) => l.includes("not reconciled"))).toEqual([]);
    // The aftermath (after the refresh and the revert), the dry run and the call each read the
    // asset's add, its clip, the refresh (and the revert): a handful, not 600.
    expect(read).toBeGreaterThan(0);
    expect(read).toBeLessThan(30);
  }, 120_000);

  // Review 5, item 4: an asset added by a plain edit (an import) has no refreshes to reconcile:
  // its log is not read. An add by an undo, redo, revert or copy is (it may put refreshes back).
  test("a_plain_import_reads_no_log", async () => {
    const s = await setup();
    const reads: string[] = [];
    const r0 = s.aftermathRegistry as unknown as Record<"assetLog", (...a: unknown[]) => Effect.Effect<unknown, unknown>>;
    const assetLog = r0.assetLog;
    r0.assetLog = (...a: unknown[]) => {
      reads.push(a[2] as string);
      return assetLog(...a);
    };
    const { location: _, id: _id, ...fields } = (await s.read()) as unknown as Record<string, unknown>;
    const add = { op: "asset.add", id: "$n", ...fields, location: { root: { kind: "project" }, path: "media/new.mp4" } };
    const done = JSON.parse(await s.engine.commit(tx("t-import", (await s.snapshot()).rev, [add]))) as CommittedTx;
    await s.told(done);
    expect(reads).toEqual([]);
    // Its removal undone (an add by an undo) is read.
    const id = done.bindings["$n"]!;
    await s.told(JSON.parse(await s.engine.commit(tx("t-rm", (await s.snapshot()).rev, [{ op: "asset.remove", id }]))) as CommittedTx);
    await s.history("undo", { txId: "u-rm", author: "test" });
    expect(reads).toEqual([id]);
  }, 60_000);
});
