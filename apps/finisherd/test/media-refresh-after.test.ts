// 6E plan Task 29: what follows an automatic refresh (`media/refresh-after.ts`): the notice, the
// status list (`project.status`), an undo that restores the old file and declines the new one, a
// redo, the old caches (media and analysis) pinned while the refresh can be undone and the new
// content's caches queued. Real files in a temp folder, the real engine and probe
// (`support/refresh-harness.ts`).
import { mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import { type CommittedTx, type Recipe, SCHEMA_VERSION } from "@finisher/core-types";
import { AnalysisCache, analysisArtifactRef, blake3Hex, MediaCache, probe, testHooks } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { describe, expect, test, vi } from "vitest";
import { toFinError } from "../src/errors.ts";
import type { HandlerCtx } from "../src/handler-ctx.ts";
import { MEDIA_CAPABILITIES } from "../src/jobs/kinds/media.capabilities.ts";
import { MEDIA_PCM } from "../src/jobs/kinds/media.pcm.ts";
import { MEDIA_PROXY } from "../src/jobs/kinds/media.proxy.ts";
import type { MediaCacheService } from "../src/media/cache.ts";
import { fileHolds, REFRESH_AUTHOR } from "../src/media/refresh.ts";
import { type AftermathRegistry, holderOf, RefreshAftermath } from "../src/media/refresh-after.ts";
import { mediaRefresh } from "../src/media/refresh-rpc.ts";
import { mediaWiring } from "../src/media/wiring.ts";
import { rpcHandlers } from "../src/project-rpc.ts";
import { makeProjectRegistry } from "../src/projects.ts";
import { writeEntry } from "./support/media-entry.ts";
import { inProject, makeAv1Fixture, projectLocation } from "./support/media.ts";
import { setup, tx, useRefreshHarness, work, type S } from "./support/refresh-harness.ts";

useRefreshHarness();

/** The clip (`on`'s: the first asset's by default) rewritten `seconds` long and refreshed on its own on `branch`. */
async function refreshed(s: S, seconds = 5, branch = "main", on: Pick<S, "read" | "rewrite" | "consider"> = s) {
  const was = await on.read(branch);
  on.rewrite({ seconds });
  const [r] = await on.consider(branch);
  if (r === undefined || !("refreshed" in r)) throw new Error(`expected a refresh, got ${JSON.stringify(r)}`);
  return { was, txId: r.refreshed.txId, to: r.refreshed.fingerprint };
}

/** A history call on the refresh's own stack (what a person's rollback of it would record). */
const onRefreshStack = (s: S, op: "undo" | "redo", txId: string, branch = "main") => s.history(op, { txId, author: "test", stack: REFRESH_AUTHOR, branch });

/** A person's own commit, told to the aftermath as the registry's `onCommitted` would. */
async function personCommits(s: S, txId: string, ops: unknown[], branch = "main"): Promise<CommittedTx> {
  const head = await s.snapshot(branch);
  const done = JSON.parse(await s.engine.commit(JSON.stringify({ ...JSON.parse(tx(txId, head.rev, ops)), branch }))) as CommittedTx;
  await s.told(done);
  return done;
}

/** A track added by a person: an edit that has nothing to do with the refresh. */
async function personAddsTrack(s: S, txId: string, branch = "main"): Promise<CommittedTx> {
  const snap = (await s.snapshot(branch)) as unknown as { project: { timelines: Array<{ id: string }> } };
  return personCommits(s, txId, [{ op: "track.add", id: "$t", timeline: snap.project.timelines[0]!.id, kind: "video" }], branch);
}

/** `project.status` through its handler (`project-rpc.ts`, where `autoRefreshed` is merged in). */
async function projectStatus(s: S, after: RefreshAftermath = s.after): Promise<{ autoRefreshed: unknown[] }> {
  const ctx = { registry: { status: () => Effect.succeed({ projectId: s.pid }) }, mediaProxy: { refreshed: (id: string) => after.list(id) }, guard: (_tag: string, e: unknown) => e } as unknown as HandlerCtx;
  return (await Effect.runPromise(rpcHandlers(ctx)["project.status"]({ projectId: s.pid } as never) as never)) as { autoRefreshed: unknown[] };
}

/** Every file under `dir`, recursively. */
function filesUnder(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? filesUnder(p) : [p];
  });
}

/** A media cache entry and an analysis artifact made from `fingerprint` (the old content's caches), and a media entry of each of `more`. */
async function oldCaches(s: S, fingerprint: string, more: ReadonlyArray<string> = []) {
  const cache = await MediaCache.open(s.serverData);
  const analysis = await AnalysisCache.open(s.serverData);
  s.useCache(cache, analysis);
  const out = join(s.base, `job-${fingerprint.slice(-8)}`);
  mkdirSync(out, { recursive: true });
  const entry = writeEntry(out, fingerprint, { "p.bin": "old" });
  await cache.commit(out, entry, []);
  const recipe: Recipe = {
    spec: { analyzer: "transcribe", analyzerVersion: "1.0.0+s1", models: ["a".repeat(64)], params: { language: "en" } },
    input: { fingerprint, stream: 0, feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 1, audioVersion: 1, decoderClass: "ffmpeg-7" } },
    runtime: { ort: "1.22.0", provider: "cpu" },
  };
  const text = JSON.stringify({ language: "en", models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" }, words: [{ text: "Hi", startMs: 0, endMs: 400, conf: 0.9, timing: "aligned", filler: false }], segments: [{ startMs: 0, endMs: 400, words: [0, 1] }], silences: [] });
  writeFileSync(join(out, "artifact.json"), text);
  const artifact = analysisArtifactRef(recipe, "transcript");
  await analysis.commit({ outDir: out, file: "artifact.json", bytes: Buffer.byteLength(text), contentBlake3: blake3Hex(Buffer.from(text)), artifact, recipe, durationMs: 4000, projects: [] });
  const pins = async () => ({ media: await cache.pinsOf(entry), analysis: await analysis.pinsOf(artifact) });
  const others = new Map([[fingerprint, entry]]);
  for (const f of more) {
    if (others.has(f)) continue;
    const dir = join(s.base, `job-${f.slice(-8)}`);
    mkdirSync(dir, { recursive: true });
    const e = writeEntry(dir, f, { "p.bin": "old" });
    await cache.commit(dir, e, []);
    others.set(f, e);
  }
  /** The media pins of the entry of `f` (`fingerprint` or one of `more`). */
  const pinsOf = async (f: string) => cache.pinsOf(others.get(f)!);
  const close = async () => {
    await cache.close();
    await analysis.close();
  };
  return { cache, analysis, entry, artifact, pins, pinsOf, close };
}

const PERSON = { kind: "local", id: "owner", scopes: ["project.write"], projects: "*", branches: "*", human: true } as never;
const deps = (s: S) => ({ ...s.deps, vetted: s.vetted, declined: s.declined, auto: s.auto });

/** `fin asset refresh --undo` of refresh `txId` of `asset`: the dry run, then the real call binding what it showed. */
async function personReverts(s: S, txId: string, d: ReturnType<typeof deps>, asset = s.asset): Promise<void> {
  const req = { projectId: s.pid, branch: "main", asset, action: "undo" as const, author: "owner" };
  const dry = await Effect.runPromise(mediaRefresh(d, PERSON, undefined, { ...req, dryRun: true }));
  expect(dry.assets[0]?.refreshUndone?.refreshTxId).toBe(txId);
  await Effect.runPromise(mediaRefresh(d, PERSON, undefined, { ...req, expect: [{ asset, fingerprint: dry.assets[0]!.fingerprint, refreshTxId: txId }] }));
}

/** A checkpoint `name` at the head of main (what `fin undo --to <name>` goes back to). */
const checkpoint = (s: S, name: string) => s.engine.checkpoint(JSON.stringify({ txId: `cp-${name}`, author: "owner", branch: "main", name }));

/**
 * A new server run: a fresh aftermath (over the same declined and vetted records) that hears the
 * records written from now on, and the caches opened again (no pin outlives a run), with an entry
 * of the asset's fingerprint now and of each of `more`. `was`: the last run's caches, closed first.
 */
async function restarted(s: S, more: ReadonlyArray<string> = [], was?: { close: () => Promise<void> }) {
  await was?.close();
  s.restart();
  const c = await oldCaches(s, (await s.read()).fingerprint, more);
  const history = (op: "undo" | "redo", txId: string, req: Record<string, unknown> = {}) => s.history(op, { txId, author: "owner", ...req });
  return { c, history, revert: (txId: string) => personReverts(s, txId, deps(s)) };
}

/** A refresh's pin holder on `branch` (`holderOf`). */
const holder = (s: Pick<S, "pid">, txId: string, branch = "main") => holderOf(s.pid, branch, txId);

describe("after an automatic refresh", () => {
  test("auto_refresh_notice_and_status", async () => {
    const s = await setup();
    s.after.opened(s.pid);
    const { txId } = await refreshed(s);
    // One notice: the file's name, the durations, never its path.
    const notices = s.logs.filter((l) => l.startsWith(`asset ${s.asset} refreshed`));
    expect(notices).toEqual([`asset ${s.asset} refreshed: its file changed on disk; duration 4 → 5 (clip.mp4)`]);
    expect(s.logs.join("\n")).not.toContain(s.real);
    // A person's own `asset.update` of the same asset (the file changed again) is not listed:
    // only `system:refresh` records are.
    s.rewrite({ seconds: 6 });
    const p = JSON.parse(await probe(s.clip)) as Record<string, unknown>;
    const { location } = (await s.read()) as unknown as { location: unknown };
    await personCommits(s, "t-person", [{ op: "asset.update", id: s.asset, kind: "media", location, fingerprint: p.fingerprint, duration: p.duration, video: p.video, audio: p.audio }]);
    expect((await s.read()).fingerprint).toBe(p.fingerprint);
    // `project.status` (what `fin status` reads): the refresh, since the project opened.
    expect((await projectStatus(s)).autoRefreshed).toEqual([{ asset: s.asset, refreshedAt: expect.any(Number), txId, branch: "main" }]);
    // The list starts again when the project opens again.
    s.after.opened(s.pid);
    expect((await projectStatus(s)).autoRefreshed).toEqual([]);
  }, 60_000);

  test("undo_restores_old_fingerprint_and_streams", async () => {
    const s = await setup();
    const { was, to } = await refreshed(s);
    expect((await s.read()).fingerprint).toBe(to);
    const undone = await onRefreshStack(s, "undo", "u1");
    expect(undone.committed).toHaveLength(1);
    expect(await s.read()).toEqual(was);
  }, 60_000);

  test("undo_declines_that_fingerprint", async () => {
    const s = await setup();
    const { was, to } = await refreshed(s);
    await onRefreshStack(s, "undo", "u1");
    expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
    // The asset reads changed again (the file on disk is the new one), and is not refreshed to it
    // again nor offered: nothing committed.
    expect(await fileHolds(s.clip, was.fingerprint)).toBe(false);
    const commits = s.commits.length;
    expect(await s.consider()).toEqual([{ asset: s.asset, declined: true }]);
    expect(s.commits).toHaveLength(commits);
    expect(await s.auto.changedOn(s.pid, "main")).toEqual([]);
    expect((await s.read()).fingerprint).toBe(was.fingerprint);
    // The vetted row followed the asset back: a later change of the file is refreshed on its own.
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
    const again = await refreshed(s, 6);
    expect(again.to).not.toBe(to);
    expect((await s.read()).fingerprint).toBe(again.to);
  }, 60_000);

  test("undo_after_a_restart_declines_each_refresh_in_turn", async () => {
    const s = await setup();
    // A → B, then B → C.
    const first = await refreshed(s, 5);
    const second = await refreshed(s, 6);
    // A new server run: the aftermath never saw either refresh; the log tells it.
    s.restart();
    const undo = (txId: string) => onRefreshStack(s, "undo", txId);
    await undo("u1");
    expect((await s.read()).fingerprint).toBe(second.was.fingerprint);
    expect(s.declined.list(s.pid, s.asset)).toEqual([second.to]);
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(first.to);
    await undo("u2");
    expect((await s.read()).fingerprint).toBe(first.was.fingerprint);
    expect([...s.declined.list(s.pid, s.asset)].sort()).toEqual([first.to, second.to].sort());
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(first.was.fingerprint);
  }, 60_000);

  test("a_persons_undo_after_a_restart_declines_the_refresh", async () => {
    const s = await setup();
    const { was, txId, to } = await refreshed(s);
    // A new server run: its aftermath never saw the refresh, and no pin outlived the last run.
    const r = await restarted(s, [was.fingerprint]);
    try {
      await r.revert(txId);
      expect((await s.read()).fingerprint).toBe(was.fingerprint);
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
      // The person's undo of that revert, in the same run: the refresh this run never saw is back,
      // its old content pinned for it (the revert took nothing back this run knew of).
      await r.history("undo", "v1");
      expect((await s.read()).fingerprint).toBe(to);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(to);
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      expect(s.after.holds(s.pid, txId)).toBe(true);
      await vi.waitFor(async () => expect(await r.c.pinsOf(was.fingerprint)).toEqual([holder(s, txId)]));
    } finally {
      await r.c.close();
    }
  }, 60_000);

  test("undo_of_a_persons_revert_after_a_restart_puts_the_refresh_back", async () => {
    const s = await setup();
    const { was, txId, to } = await refreshed(s);
    // The person's revert, before the restart: the row on the old file, the new one declined.
    await personReverts(s, txId, deps(s));
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
    const r = await restarted(s);
    try {
      // Their own undo of it, after: the refresh back, as a redo would (the original file is not declined).
      await r.history("undo", "v1");
      expect((await s.read()).fingerprint).toBe(to);
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(to);
      expect(s.after.holds(s.pid, txId)).toBe(true);
      await vi.waitFor(async () => expect(await r.c.pins()).toEqual({ media: [holder(s, txId)], analysis: [holder(s, txId)] }));
      // And their redo of that undo: reverted again.
      await r.history("redo", "w1");
      expect((await s.read()).fingerprint).toBe(was.fingerprint);
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
      expect(s.after.holds(s.pid, txId)).toBe(false);
      await vi.waitFor(async () => expect(await r.c.pins()).toEqual({ media: [], analysis: [] }));
    } finally {
      await r.c.close();
    }
  }, 60_000);

  test("undo_to_over_two_reverts_after_a_restart_and_its_redo", async () => {
    const s = await setup();
    // A → B, then B → C; both reverted by `--undo` (C → B, then B → A), before a restart.
    const first = await refreshed(s, 5);
    const second = await refreshed(s, 6);
    await checkpoint(s, "c0");
    await personReverts(s, second.txId, deps(s));
    await personReverts(s, first.txId, deps(s));
    const declined = [first.to, second.to].sort();
    expect((await s.read()).fingerprint).toBe(first.was.fingerprint);
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(first.was.fingerprint);
    expect([...s.declined.list(s.pid, s.asset)].sort()).toEqual(declined);
    const r = await restarted(s, [first.to]);
    try {
      // `fin undo --to c0`, after it: one undo record of both reverts, both refreshes in effect again.
      const u = await r.history("undo", "u1", { to: "c0" });
      expect(u.committed.map((c) => (c.link as { undoes?: unknown[] } | undefined)?.undoes?.length)).toEqual([2]);
      expect((await s.read()).fingerprint).toBe(second.to);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(second.to);
      expect([...s.declined.list(s.pid, s.asset)].sort()).toEqual(declined);
      expect([s.after.holds(s.pid, first.txId), s.after.holds(s.pid, second.txId)]).toEqual([true, true]);
      // Each refresh's own old content held for it: A for the first, B for the second.
      await vi.waitFor(async () => expect(await r.c.pins()).toEqual({ media: [holder(s, first.txId)], analysis: [holder(s, first.txId)] }));
      await vi.waitFor(async () => expect(await r.c.pinsOf(first.to)).toEqual([holder(s, second.txId)]));
      // Its redo: both reverted again, the row back on A, the pins gone.
      await r.history("redo", "w1");
      expect((await s.read()).fingerprint).toBe(first.was.fingerprint);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(first.was.fingerprint);
      expect([...s.declined.list(s.pid, s.asset)].sort()).toEqual(declined);
      expect([s.after.holds(s.pid, first.txId), s.after.holds(s.pid, second.txId)]).toEqual([false, false]);
      await vi.waitFor(async () => expect(await r.c.pins()).toEqual({ media: [], analysis: [] }));
      await vi.waitFor(async () => expect(await r.c.pinsOf(first.to)).toEqual([]));
    } finally {
      await r.c.close();
    }
  }, 120_000);

  test("undo_to_over_a_revert_and_another_assets_update_after_a_restart", async () => {
    const s = await setup();
    const b = await s.second();
    const made = JSON.parse(await s.engine.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "feature", from: "main" }))) as { branchInfo: { id: string } };
    // B refreshed on a child branch: its vetted row (per project) on the refreshed file, main on the old one.
    const rb = await refreshed(s, 5, made.branchInfo.id, b);
    const { was, txId, to } = await refreshed(s, 5);
    await checkpoint(s, "c0");
    await personReverts(s, txId, deps(s));
    // A person's own `asset.update` of B on main, to the file as it is now.
    const { kind, location, fingerprint, duration, video, audio } = (await b.read(made.branchInfo.id)) as unknown as Record<string, unknown>;
    await personCommits(s, "t-b", [{ op: "asset.update", id: b.asset, kind, location, fingerprint, duration, video, audio }]);
    expect((await b.read()).fingerprint).toBe(rb.to);
    const r = await restarted(s, [was.fingerprint, rb.to]);
    try {
      // `fin undo --to c0`: the revert and the person's edit of B taken back in one record.
      const u = await r.history("undo", "u1", { to: "c0" });
      expect(u.committed.map((c) => (c.link as { undoes?: unknown[] } | undefined)?.undoes?.length)).toEqual([2]);
      expect((await s.read()).fingerprint).toBe(to);
      expect((await b.read()).fingerprint).toBe(rb.was.fingerprint);
      // The refresh is the first asset's alone: its row forward, its old content pinned for it.
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(to);
      expect(s.after.holds(s.pid, txId)).toBe(true);
      await vi.waitFor(async () => expect(await r.c.pinsOf(was.fingerprint)).toEqual([holder(s, txId)]));
      // B's row and caches are not the revert's: the row stays on the refreshed file (B's refresh is the feature branch's), nothing pinned on main.
      expect(s.vetted.get(s.pid, b.asset)?.fingerprint).toBe(rb.to);
      expect(await r.c.pinsOf(rb.to)).toEqual([]);
      expect(s.declined.list(s.pid, b.asset)).toEqual([]);
      // Its redo takes back the refresh only.
      await r.history("redo", "w1");
      expect((await s.read()).fingerprint).toBe(was.fingerprint);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
      expect(s.after.holds(s.pid, txId)).toBe(false);
      await vi.waitFor(async () => expect(await r.c.pinsOf(was.fingerprint)).toEqual([]));
      expect(s.vetted.get(s.pid, b.asset)?.fingerprint).toBe(rb.to);
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      expect(s.declined.list(s.pid, b.asset)).toEqual([]);
    } finally {
      await r.c.close();
    }
  }, 120_000);

  test("undo_to_over_two_assets_reverts_and_its_redo", async () => {
    const s = await setup();
    const b = await s.second();
    const c = await oldCaches(s, (await s.read()).fingerprint, [(await b.read()).fingerprint]);
    try {
      // A and B refreshed, each reverted by `--undo`, then `fin undo --to` over both reverts, then its redo, in one run.
      const ra = await refreshed(s, 5);
      const rb = await refreshed(s, 5, "main", b);
      await checkpoint(s, "c0");
      await personReverts(s, ra.txId, deps(s));
      await personReverts(s, rb.txId, deps(s), b.asset);
      expect([s.after.holds(s.pid, ra.txId), s.after.holds(s.pid, rb.txId)]).toEqual([false, false]);
      const u = await s.history("undo", { txId: "u1", author: "owner", to: "c0" });
      expect(u.committed.map((x) => (x.link as { undoes?: unknown[] } | undefined)?.undoes?.length)).toEqual([2]);
      expect([(await s.read()).fingerprint, (await b.read()).fingerprint]).toEqual([ra.to, rb.to]);
      expect([s.vetted.get(s.pid, s.asset)?.fingerprint, s.vetted.get(s.pid, b.asset)?.fingerprint]).toEqual([ra.to, rb.to]);
      expect([s.after.holds(s.pid, ra.txId), s.after.holds(s.pid, rb.txId)]).toEqual([true, true]);
      await vi.waitFor(async () => expect([(await c.pins()).media, await c.pinsOf(rb.was.fingerprint)]).toEqual([[holder(s, ra.txId)], [holder(s, rb.txId)]]));
      // The redo of that undo takes both back again.
      await s.history("redo", { txId: "w1", author: "owner" });
      expect([(await s.read()).fingerprint, (await b.read()).fingerprint]).toEqual([ra.was.fingerprint, rb.was.fingerprint]);
      expect([s.vetted.get(s.pid, s.asset)?.fingerprint, s.vetted.get(s.pid, b.asset)?.fingerprint]).toEqual([ra.was.fingerprint, rb.was.fingerprint]);
      expect([s.after.holds(s.pid, ra.txId), s.after.holds(s.pid, rb.txId)]).toEqual([false, false]);
      await vi.waitFor(async () => expect([await c.pins(), await c.pinsOf(rb.was.fingerprint)]).toEqual([{ media: [], analysis: [] }, []]));
      expect([s.declined.list(s.pid, s.asset), s.declined.list(s.pid, b.asset)]).toEqual([[ra.to], [rb.to]]);
    } finally {
      await c.close();
    }
  }, 120_000);

  test("two_refreshes_of_one_asset", async () => {
    const s = await setup();
    s.after.opened(s.pid);
    const c = await oldCaches(s, (await s.read()).fingerprint);
    try {
      const first = await refreshed(s, 5);
      const second = await refreshed(s, 6);
      expect((await projectStatus(s)).autoRefreshed).toEqual([
        { asset: s.asset, refreshedAt: expect.any(Number), txId: first.txId, branch: "main" },
        { asset: s.asset, refreshedAt: expect.any(Number), txId: second.txId, branch: "main" },
      ]);
      // A's caches held for the first refresh; the second's old content (B) has none yet.
      expect(await c.pins()).toEqual({ media: [holder(s, first.txId)], analysis: [holder(s, first.txId)] });
      expect(s.after.holds(s.pid, first.txId) && s.after.holds(s.pid, second.txId)).toBe(true);
      // Undone newest first: C declined and the second's pin gone, the first still held.
      await onRefreshStack(s, "undo", "u1");
      expect(s.declined.list(s.pid, s.asset)).toEqual([second.to]);
      expect([s.after.holds(s.pid, first.txId), s.after.holds(s.pid, second.txId)]).toEqual([true, false]);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(first.to);
      await onRefreshStack(s, "undo", "u2");
      expect([...s.declined.list(s.pid, s.asset)].sort()).toEqual([first.to, second.to].sort());
      await vi.waitFor(async () => expect(await c.pins()).toEqual({ media: [], analysis: [] }));
      expect((await s.read()).fingerprint).toBe(first.was.fingerprint);
    } finally {
      await c.close();
    }
  }, 60_000);

  test("undo_redo_undo", async () => {
    const s = await setup();
    const c = await oldCaches(s, (await s.read()).fingerprint);
    try {
      const { was, txId, to } = await refreshed(s);
      const held = { media: [holder(s, txId)], analysis: [holder(s, txId)] };
      expect(await c.pins()).toEqual(held);
      await onRefreshStack(s, "undo", "u1");
      await vi.waitFor(async () => expect(await c.pins()).toEqual({ media: [], analysis: [] }));
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
      // The redo puts the refresh back: its old content pinned again, the row on the new file.
      await onRefreshStack(s, "redo", "r1");
      expect((await s.read()).fingerprint).toBe(to);
      expect(s.after.holds(s.pid, txId)).toBe(true);
      await vi.waitFor(async () => expect(await c.pins()).toEqual(held));
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(to);
      // Undone again: back on the old file, the pin released, the row back too.
      await onRefreshStack(s, "undo", "u2");
      expect(await s.read()).toEqual(was);
      expect(s.after.holds(s.pid, txId)).toBe(false);
      await vi.waitFor(async () => expect(await c.pins()).toEqual({ media: [], analysis: [] }));
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
    } finally {
      await c.close();
    }
  }, 60_000);

  test("a_persons_undo_of_their_revert_and_its_redo", async () => {
    const s = await setup();
    const c = await oldCaches(s, (await s.read()).fingerprint);
    try {
      const { was, txId, to } = await refreshed(s);
      const held = { media: [holder(s, txId)], analysis: [holder(s, txId)] };
      const none = { media: [], analysis: [] };
      /** Where the asset, the pins, the vetted row and the declined list stand after the revert. */
      const at = async (fingerprint: string, pins: typeof held | typeof none) => {
        expect((await s.read()).fingerprint).toBe(fingerprint);
        expect(s.after.holds(s.pid, txId)).toBe(pins === held);
        await vi.waitFor(async () => expect(await c.pins()).toEqual(pins));
        expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(fingerprint);
        // Declined from the revert on, whichever way the refresh went since.
        expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      };
      // `fin asset refresh --undo`: the person's revert.
      const deps = { ...s.deps, vetted: s.vetted, declined: s.declined, auto: s.auto };
      const who = { kind: "local", id: "owner", scopes: ["project.write"], projects: "*", branches: "*", human: true } as never;
      const dry = await Effect.runPromise(mediaRefresh(deps, who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, action: "undo", dryRun: true }));
      await Effect.runPromise(mediaRefresh(deps, who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, action: "undo", author: "owner", expect: [{ asset: s.asset, fingerprint: dry.assets[0]!.fingerprint, refreshTxId: txId }] }));
      await at(was.fingerprint, none);
      // The person's own undo of it: the refresh back (still declined, as after a redo).
      await s.history("undo", { txId: "v1", author: "owner" });
      await at(to, held);
      // Their redo: the refresh undone again.
      await s.history("redo", { txId: "w1", author: "owner" });
      await at(was.fingerprint, none);
      // And undone once more: back again.
      await s.history("undo", { txId: "x1", author: "owner" });
      await at(to, held);
    } finally {
      await c.close();
    }
  }, 60_000);

  test("undo_of_an_unrelated_edit_changes_nothing", async () => {
    const s = await setup();
    const c = await oldCaches(s, (await s.read()).fingerprint);
    try {
      const { txId, to } = await refreshed(s);
      await personAddsTrack(s, "t-track");
      // The person's own undo takes back their own edit, not the refresh.
      const r = await s.history("undo", { txId: "u1", author: "test" });
      expect(r.committed).toHaveLength(1);
      expect((await s.read()).fingerprint).toBe(to);
      expect(s.declined.list(s.pid, s.asset)).toEqual([]);
      expect(s.after.holds(s.pid, txId)).toBe(true);
      expect(await c.pins()).toEqual({ media: [holder(s, txId)], analysis: [holder(s, txId)] });
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(to);
    } finally {
      await c.close();
    }
  }, 60_000);

  test("refresh_on_another_branch", async () => {
    const s = await setup();
    s.after.opened(s.pid);
    const made = JSON.parse(await s.engine.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "feature", from: "main" }))) as { branchInfo: { id: string } };
    const branch = made.branchInfo.id;
    const main = await s.read();
    const { was, txId, to } = await refreshed(s, 5, branch);
    expect(was.fingerprint).toBe(main.fingerprint);
    // Refreshed there only; listed with that branch (`fin status` shows a branch's own).
    expect((await s.read(branch)).fingerprint).toBe(to);
    expect((await s.read()).fingerprint).toBe(main.fingerprint);
    expect((await projectStatus(s)).autoRefreshed).toEqual([{ asset: s.asset, refreshedAt: expect.any(Number), txId, branch }]);
    // Its undo, on that branch, restores and declines.
    await onRefreshStack(s, "undo", "u1", branch);
    expect(await s.read(branch)).toEqual(was);
    expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
    expect(s.after.holds(s.pid, txId)).toBe(false);
  }, 60_000);

  test("old_caches_pinned_until_undo_closes", async () => {
    const s = await setup();
    const c = await oldCaches(s, (await s.read()).fingerprint);
    try {
      const { txId } = await refreshed(s);
      // Every entry of the old content, media and analysis, held for the refresh.
      expect(await c.pins()).toEqual({ media: [holder(s, txId)], analysis: [holder(s, txId)] });
      expect(s.after.holds(s.pid, txId)).toBe(true);
      // Held against eviction while the refresh can be undone.
      await c.cache.gc(0);
      await c.analysis.gc(0);
      expect(await c.cache.lookup(c.entry)).not.toBeNull();
      expect(await c.analysis.get(c.artifact)).not.toBeNull();
      // Undone: the pins go.
      await onRefreshStack(s, "undo", "u1");
      await vi.waitFor(async () => expect(await c.pins()).toEqual({ media: [], analysis: [] }));
      expect(s.after.holds(s.pid, txId)).toBe(false);
    } finally {
      await c.close();
    }
  }, 60_000);

  test("old_caches_released_when_the_asset_is_removed", async () => {
    const s = await setup();
    const c = await oldCaches(s, (await s.read()).fingerprint);
    try {
      const { txId } = await refreshed(s);
      expect(await c.pins()).toEqual({ media: [holder(s, txId)], analysis: [holder(s, txId)] });
      // The asset's items go first (an asset in use cannot be removed), then the asset.
      const snap = (await s.snapshot()) as unknown as { project: { timelines: Array<{ tracks: Array<{ items: Array<{ id: string }> }> }> } };
      const items = snap.project.timelines.flatMap((t) => t.tracks.flatMap((tr) => tr.items.map((i) => i.id)));
      await personCommits(s, "t-rm", [...items.map((id) => ({ op: "item.delete", item: id, mode: "lift" })), { op: "asset.remove", id: s.asset }]);
      await vi.waitFor(async () => expect(await c.pins()).toEqual({ media: [], analysis: [] }));
    } finally {
      await c.close();
    }
  }, 60_000);

  test("old_caches_pinned_again_when_an_undo_brings_the_asset_back", async () => {
    const s = await setup();
    const c = await oldCaches(s, (await s.read()).fingerprint);
    try {
      const { txId } = await refreshed(s);
      const snap = (await s.snapshot()) as unknown as { project: { timelines: Array<{ tracks: Array<{ items: Array<{ id: string }> }> }> } };
      const items = snap.project.timelines.flatMap((t) => t.tracks.flatMap((tr) => tr.items.map((i) => i.id)));
      await personCommits(s, "t-rm", [...items.map((id) => ({ op: "item.delete", item: id, mode: "lift" })), { op: "asset.remove", id: s.asset }]);
      await vi.waitFor(async () => expect(await c.pins()).toEqual({ media: [], analysis: [] }));
      // The person's undo of the removal: the asset, and its refresh with it, back; its old content pinned again.
      await s.history("undo", { txId: "u1", author: "test" });
      expect((await s.read()).fingerprint).toBeDefined();
      await vi.waitFor(async () => expect(await c.pins()).toEqual({ media: [holder(s, txId)], analysis: [holder(s, txId)] }));
      expect(s.after.holds(s.pid, txId)).toBe(true);
    } finally {
      await c.close();
    }
  }, 60_000);

  test("settle_waits_for_the_reconciles_running_when_called_not_later_ones", async () => {
    const gates = new Map<string, () => void>();
    const registry = {
      snapshot: (_p: string, b: string) => Effect.promise(() => new Promise<void>((done) => gates.set(b, done))).pipe(Effect.as({ rev: 1, project: { assets: {} } })),
      snapshotAt: () => Effect.die("unused"),
      assetLog: () => Effect.die("unused"),
      txGet: () => Effect.succeed(null),
    } as unknown as AftermathRegistry;
    const after = new RefreshAftermath({ cache: () => undefined, registry: () => registry, log: () => undefined });
    const touch = (branch: string) => ({ rev: 2, tx: { txId: `t-${branch}`, author: "owner", branch, ops: [{ op: "asset.update", id: "a", fingerprint: "B" }] }, bindings: {}, diff: { changes: [] } }) as unknown as CommittedTx;
    after.committed("p", touch("one"));
    await vi.waitFor(() => expect(gates.has("one")).toBe(true));
    let settled = false;
    const done = after.settle("p").then(() => (settled = true));
    // A reconcile of another branch, started after the call, never ends while the first does.
    after.committed("p", touch("two"));
    await vi.waitFor(() => expect(gates.has("two")).toBe(true));
    gates.get("one")!();
    await done;
    expect(settled).toBe(true);
    gates.get("two")!();
    await after.settle();
  });

  test("journal_has_no_path", async () => {
    const s = await setup();
    const { txId } = await refreshed(s);
    // The record holds the asset's location (its linked folder's id and the file's name), never
    // the file's path; nothing else is written for the refresh.
    const t = s.commits.find((c) => c.author === REFRESH_AUTHOR);
    expect(t).toBeDefined();
    expect(JSON.stringify(t)).not.toContain(s.real);
    expect(JSON.stringify(t)).not.toContain(s.base);
    // The project's files (its records, `.finisher/`) never name the file's folder.
    for (const f of filesUnder(s.dir)) expect(readFileSync(f).includes(Buffer.from(s.real)), f).toBe(false);
    expect(s.logs.some((l) => l.includes(s.real))).toBe(false);
    expect(txId).toEqual(expect.any(String));
  }, 60_000);
});

describe("the new content's caches", () => {
  test("new_caches_built_in_background", async () => {
    const sd = join(work, "wiring");
    mkdirSync(join(sd, "p"), { recursive: true });
    // A real AV1 file on a video track (its 1080 proxy) and a WAV on an audio track (its pcm48),
    // and a capability answer with software AV1.
    const film = join(sd, "p", "m.mp4");
    const sound = join(sd, "p", "s.wav");
    makeAv1Fixture(film, 12, "160x90");
    testHooks!.writeFixture("wav", sound);
    const report = { codecs: { video: [{ codec: "av1", decode: "software", encode: "software", backends: ["dav1d", "svt-av1"] }] }, gpu: null, worker: { version: "0", renderVersion: 2 } };
    // Each submission, and a wait for the one a test expects (no fixed time: a loaded host is slow).
    const submitted: Array<{ kind: string; fingerprint: string; params: Record<string, unknown> }> = [];
    const waiters: Array<() => void> = [];
    const until = (kind: string, fingerprint: string) =>
      new Promise<void>((resolve) => {
        const check = () => submitted.some((j) => j.kind === kind && j.fingerprint === fingerprint) && (resolve(), true);
        if (!check()) waiters.push(() => void check());
      });
    const engine = {
      submit: (_: unknown, req: { kind: string; params: unknown }) =>
        Effect.sync(() => {
          if (req.kind === MEDIA_CAPABILITIES) return { id: "caps", state: "queued" } as JobView;
          const params = req.params as Record<string, unknown>;
          submitted.push({ kind: req.kind, fingerprint: params.fingerprint as string, params });
          for (const w of waiters) w();
          return { id: `j${submitted.length}`, state: "queued" } as JobView;
        }),
      wait: () => Effect.succeed([{ id: "caps", state: "succeeded", result: report } as unknown as JobView]),
      get: () => Effect.die(0),
      onDone: () => () => {},
    };
    const wiringLog: string[] = [];
    const media = mediaWiring({ cache: undefined } as unknown as MediaCacheService, { onDrop: () => {} }, (m) => wiringLog.push(m));
    const scope = Effect.runSync(Scope.make());
    try {
      const r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(sd, { onOpened: media.onOpened, onCommitted: media.onCommitted })));
      media.start(engine as never, { registerStage: () => {}, registry: { list: () => [], onRootsChanged: () => () => undefined } } as never, r);
      const { projectId } = await Effect.runPromise(r.create(join(sd, "p"), "Reg", "30"));
      const fields = async (file: string) => {
        const p = JSON.parse(await probe(file)) as { fingerprint: string; duration: string; video?: unknown; audio?: unknown };
        return { fingerprint: p.fingerprint, duration: p.duration, ...(p.video == null ? {} : { video: p.video }), ...(p.audio == null ? {} : { audio: p.audio }) };
      };
      const filmAt = projectLocation(inProject(join(sd, "p"), film));
      const soundAt = projectLocation(inProject(join(sd, "p"), sound));
      const [f1, s1] = [await fields(film), await fields(sound)];
      const added = await Effect.runPromise(r.commit(projectId, { txId: "t1", author: "test", branch: "main", baseRev: 0, schemaVersion: SCHEMA_VERSION, ops: [{ op: "asset.add", id: "$f", kind: "media", location: filmAt, ...f1 }, { op: "asset.add", id: "$s", kind: "media", location: soundAt, ...s1 }] }));
      const [filmId, soundId] = [added.bindings["$f"]!, added.bindings["$s"]!];
      const snap = (await Effect.runPromise(r.snapshot(projectId, "main"))) as unknown as { rev: number; project: { timelines: Array<{ id: string }> } };
      const used = await Effect.runPromise(
        r.commit(projectId, {
          txId: "t2",
          author: "test",
          branch: "main",
          baseRev: snap.rev,
          schemaVersion: SCHEMA_VERSION,
          ops: [
            { op: "track.add", id: "$a", timeline: snap.project.timelines[0]!.id, kind: "audio" },
            { op: "item.insert", id: "$i", track: "$a", at: "0", duration: "1/2", mode: "overwrite", kind: "clip", asset: soundId, sourceIn: "0" },
          ],
        }),
      );
      await until(MEDIA_PROXY, f1.fingerprint);
      await until(MEDIA_PCM, s1.fingerprint);
      // The refresh's `asset.update`s: the new content of each gets its proxy and its pcm48 in
      // the background, as a new asset would.
      makeAv1Fixture(film, 24, "160x90");
      testHooks!.writeFixture("wav:2", sound);
      const [f2, s2] = [await fields(film), await fields(sound)];
      await Effect.runPromise(r.commit(projectId, { txId: "t3", author: REFRESH_AUTHOR, branch: "main", baseRev: used.rev, schemaVersion: SCHEMA_VERSION, ops: [{ op: "asset.update", id: filmId, kind: "media", location: filmAt, ...f2 }, { op: "asset.update", id: soundId, kind: "media", location: soundAt, ...s2 }] }));
      await until(MEDIA_PROXY, f2.fingerprint);
      await until(MEDIA_PCM, s2.fingerprint);
      expect(submitted.find((j) => j.kind === MEDIA_PROXY && j.fingerprint === f2.fingerprint)?.params, wiringLog.join("\n")).toMatchObject({ tier: "1080", projectId, branch: "main" });
      expect(submitted.find((j) => j.kind === MEDIA_PCM && j.fingerprint === s2.fingerprint)?.params).toMatchObject({ recipe: "pcm48", asset: soundId, projectId, branch: "main" });
      // The film is on no audio track: no pcm48 of it.
      expect(submitted.filter((j) => j.kind === MEDIA_PCM && (j.fingerprint === f1.fingerprint || j.fingerprint === f2.fingerprint))).toEqual([]);
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  }, 600_000);
});
