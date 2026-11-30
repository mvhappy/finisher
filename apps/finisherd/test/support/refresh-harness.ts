// The automatic refresh's test harness (6E Tasks 27 and 28): a real project engine, the real probe
// and the real vetted-originals record, with real files in a temp folder.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { basename, join } from "node:path";
import { type CommittedTx, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine, probe, testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll } from "vitest";
import type { ChainProjects } from "../../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import { toFinError } from "../../src/errors.ts";
import { AutoRefresh, type AutoRefreshDeps } from "../../src/media/refresh.ts";
import { fileIdOf, UnconfinedSessions, VettedOriginals } from "../../src/media/vetted.ts";
import { DeclinedFiles } from "../../src/media/declined.ts";
import { type AftermathRegistry, RefreshAftermath } from "../../src/media/refresh-after.ts";
import type { MediaRefreshDeps } from "../../src/media/refresh-rpc.ts";
import type { AnalysisCache, MediaCache } from "@finisher/fin-node";
import { longTempDir } from "./long-tmp.ts";

export let work: string;
const engines: Engine[] = [];
const stores: ControlStore[] = [];

/** Registers the harness's folder and its clean-up on the calling test file. */
export function useRefreshHarness(): void {
beforeAll(() => {
  // Native real paths throughout (#228): `media/refresh.ts` compares the vetted path with
  // `fs/promises.realpath`'s spelling, which Windows' JS `realpathSync` does not give.
  work = longTempDir("fin-autorefresh-");
});
afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
  for (const c of stores.splice(0)) c.close();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));
}

export const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
/** The linked folder the fixtures' files are named below (arch D40). */
export const FOLDER = "01jf0000000000000000000wk3";

interface AssetJson {
  readonly kind: string;
  readonly location: unknown;
  readonly fingerprint: string;
  readonly duration?: string;
}

export type Fixture = { readonly seconds?: number; readonly fps?: number; readonly audio?: boolean; readonly sampleRate?: number };

export interface Setup {
  /** Overrides the probe fields the record holds. */
  readonly recorded?: (p: Record<string, unknown>) => Record<string, unknown>;
  /** How long the one clip reads (s). */
  readonly uses?: string;
  /** Where the file is: a linked folder (default), one reached through a link, or `workspace/shared/`. */
  readonly place?: "folder" | "linked" | "shared";
  /** Whether the server vetted it (a row; default yes). */
  readonly vet?: boolean;
  /** The fingerprint the record names (a crafted project's). */
  readonly fingerprint?: string;
}

/** A project whose asset is a 4 s, 25 fps clip with 48 kHz stereo audio, shown by one clip on a video track. */
export async function setup(opts: Setup = {}) {
  const base = realpathSync.native(mkdtempSync(join(work, "case-")));
  const serverData = join(base, "sd");
  mkdirSync(serverData);
  const dir = join(base, "proj");
  let now = 1_000;
  const clock = () => now;
  const engine = await Engine.create(serverData, dir, "P", "25");
  engines.push(engine);
  const place = opts.place ?? "folder";
  // The folder the root names, the real folder the file is in, and the location.
  const real = join(base, "real1");
  mkdirSync(real);
  const folder = place === "linked" ? join(base, "lnk") : real;
  if (place === "linked") symlinkSync(real, folder);
  const shared = join(dir, "workspace", "shared");
  if (place === "shared") mkdirSync(shared, { recursive: true });
  const clip = place === "shared" ? join(shared, "clip.mp4") : join(real, "clip.mp4");
  const location = place === "shared" ? { root: { kind: "project" }, path: "workspace/shared/clip.mp4" } : { root: { kind: "folder", id: FOLDER }, path: basename(clip) };
  testHooks!.writeFixtureMp4(clip, { seconds: 4, fps: 25, audio: true, sampleRate: 48_000 });
  const p = JSON.parse(await probe(clip)) as Record<string, unknown>;
  const fields = { duration: p.duration, video: p.video, audio: p.audio };
  const add = { op: "asset.add", id: "$a", kind: "media", location, fingerprint: opts.fingerprint ?? p.fingerprint, ...(opts.recorded?.(fields) ?? fields) };
  const { bindings } = JSON.parse(await engine.commit(tx("t-add", 0, [add]))) as { bindings: Record<string, string> };
  const asset = bindings["$a"]!;
  const snap0 = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { timelines: Array<{ id: string }> } };
  await engine.commit(
    tx("t-use", snap0.rev, [
      { op: "track.add", id: "$tr", timeline: snap0.project.timelines[0]!.id, kind: "video" },
      { op: "item.insert", id: "$i1", track: "$tr", at: "0", duration: opts.uses ?? "1", mode: "overwrite", kind: "clip", asset, sourceIn: "0" },
    ]),
  );
  mkdirSync(join(base, "ctl"));
  const control = openControlStore(join(base, "ctl"), { serverId: "sid", checkpoint: false });
  stores.push(control);
  const vetted = new VettedOriginals(control.db, { clock });
  const unconfined = new UnconfinedSessions(control.db, clock);
  const declined = new DeclinedFiles(control.db, clock);
  if (opts.vet !== false) {
    vetted.refreshed(engine.projectId, asset, { path: realpathSync.native(clip), fileId: (await fileIdOf(clip))!, fingerprint: p.fingerprint as string, by: "person" });
  }
  now += 1_000;
  const roots = { project: dir, libraries: {}, folders: { [FOLDER]: folder } };
  const commits: Array<{ author: string; ops: Array<Record<string, unknown>> }> = [];
  // 6E Task 29: what follows a refresh (the notice, the status list, the pins, an undo's decline).
  const logs: string[] = [];
  let mediaCache: MediaCache | undefined;
  let analysisCache: AnalysisCache | undefined;
  // What the aftermath reads, straight from the engine (not `deps.registry`, whose snapshots the tests count); a test may wrap its calls.
  const aftermathRegistry = {
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)), catch: toFinError }),
    snapshotAt: (_: string, b: string, rev: number) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshotAt(b, rev)), catch: toFinError }),
    historyLog: (_: string, b: string, before: number | undefined, limit: number) => Effect.tryPromise({ try: async () => JSON.parse(await engine.log(b, before, limit)), catch: toFinError }),
    assetLog: (_: string, b: string, a: string, before: number | undefined, limit: number) => Effect.tryPromise({ try: async () => JSON.parse(await engine.logOfAsset(b, a, before, limit)), catch: toFinError }),
    txGet: (_: string, txId: string) => Effect.tryPromise({ try: async () => JSON.parse((await engine.txGet(txId)) ?? "null"), catch: toFinError }),
  } as unknown as AftermathRegistry;
  const makeAftermath = () => new RefreshAftermath({ cache: () => mediaCache, analysis: () => analysisCache, declined, vetted, registry: () => aftermathRegistry, log: (m) => logs.push(m), clock });
  let after = makeAftermath();
  /** A record written, told to the aftermath as the registry's `onCommitted` would, and its reconcile awaited. */
  const told = async (c: CommittedTx) => {
    after.committed(engine.projectId, c);
    await after.settle(engine.projectId);
  };
  const useCache = (c: MediaCache, a?: AnalysisCache) => {
    mediaCache = c;
    analysisCache = a;
  };
  const writeRoots: string[] = [];
  const protectedIds: string[] = [];
  const sessionBranches: string[] = [];
  /** Runs before each head the refresh reads (the second is `refreshOp`'s, just before its probe). */
  let snapshots = 0;
  let onSnapshot: ((n: number) => Promise<void> | void) | undefined;
  const setOnSnapshot = (f: typeof onSnapshot) => {
    snapshots = 0;
    onSnapshot = f;
  };
  const projects = { isOpen: () => true, dirOf: () => dir, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;
  const deps = {
    registry: {
      resolveBranch: (_: string, b: string) => Effect.succeed(b),
      snapshot: (_: string, b: string) =>
        Effect.tryPromise({
          try: async () => {
            snapshots += 1;
            await onSnapshot?.(snapshots);
            return JSON.parse(await engine.snapshot(b));
          },
          catch: toFinError,
        }),
      snapshotAt: (_: string, b: string, rev: number) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshotAt(b, rev)), catch: toFinError }),
      commit: (_: string, t: { author: string; ops: Array<Record<string, unknown>> }, _g: unknown, meta: unknown, _reach: unknown, dryRun = false) =>
        Effect.tryPromise({
          try: async () => {
            const m = meta === undefined ? undefined : JSON.stringify(meta);
            const done = JSON.parse(await (dryRun ? engine.planCommit(JSON.stringify(t), undefined, m) : engine.commit(JSON.stringify(t), undefined, m)));
            // Only what committed: a refused or planned commit records nothing.
            if (!dryRun) {
              commits.push(t);
              await told(done);
            }
            return done;
          },
          catch: toFinError,
        }),
      dirOf: () => dir,
      rootsOf: () => roots,
      historyLog: (_: string, b: string, before: number | undefined, limit: number) => Effect.tryPromise({ try: async () => JSON.parse(await engine.log(b, before, limit)), catch: toFinError }),
      assetLog: (_: string, b: string, a: string, before: number | undefined, limit: number) => Effect.tryPromise({ try: async () => JSON.parse(await engine.logOfAsset(b, a, before, limit)), catch: toFinError }),
      txGet: (_: string, txId: string) => Effect.tryPromise({ try: async () => JSON.parse((await engine.txGet(txId)) ?? "null"), catch: toFinError }),
    },
    projects,
    vetted,
    declined,
    unconfined,
    writeRoots: async () => writeRoots,
    protectedBranches: () => protectedIds,
    inSession: (_: string, b: string) => Effect.succeed(sessionBranches.includes(b)),
    clock,
    log: (m: string) => logs.push(m),
    refreshed: (d: Parameters<RefreshAftermath["done"]>[0]) => after.done(d),
    settled: (id: string) => after.settle(id),
  } as unknown as AutoRefreshDeps & { readonly registry: MediaRefreshDeps["registry"] };
  const auto = new AutoRefresh(deps);
  const snapshot = async (branch = "main") => JSON.parse(await engine.snapshot(branch)) as { rev: number; project: { assets: Record<string, AssetJson> } };
  const read = async (branch = "main"): Promise<AssetJson> => (await snapshot(branch)).project.assets[asset]!;
  const rewrite = (f: Fixture) => testHooks!.writeFixtureMp4(clip, { seconds: 4, fps: 25, audio: true, sampleRate: 48_000, ...f });
  /** A second asset, `clip2.mp4` in the same linked folder, vetted as the first (a record over two assets); 30 fps, so no file of it is one of the first's. */
  const second = async () => {
    const file = join(real, "clip2.mp4");
    const write = (f: Fixture = {}) => testHooks!.writeFixtureMp4(file, { seconds: 4, fps: 30, audio: true, sampleRate: 48_000, ...f });
    write();
    const q = JSON.parse(await probe(file)) as Record<string, unknown>;
    const at = { root: { kind: "folder", id: FOLDER }, path: basename(file) };
    const { bindings } = JSON.parse(await engine.commit(tx("t-add2", (await snapshot()).rev, [{ op: "asset.add", id: "$b", kind: "media", location: at, fingerprint: q.fingerprint, duration: q.duration, video: q.video, audio: q.audio }]))) as { bindings: Record<string, string> };
    const id = bindings["$b"]!;
    vetted.refreshed(engine.projectId, id, { path: realpathSync.native(file), fileId: (await fileIdOf(file))!, fingerprint: q.fingerprint as string, by: "person" });
    return { asset: id, clip: file, rewrite: write, consider: (branch = "main") => auto.consider(engine.projectId, branch, [id]), read: async (branch = "main"): Promise<AssetJson> => (await snapshot(branch)).project.assets[id]! };
  };
  const consider = (branch = "main") => auto.consider(engine.projectId, branch, [asset]);
  const tick = (ms = 1_000) => {
    now += ms;
  };
  /** A history call on the engine (`undo` or `redo` on the refresh's stack), its records told to the aftermath as the registry's `onCommitted` would. */
  const history = async (op: "undo" | "redo", req: Record<string, unknown>) => {
    const r = JSON.parse(await engine[op](JSON.stringify({ branch: "main", ...req }))) as { committed: CommittedTx[] };
    for (const c of r.committed) await told(c);
    return r;
  };
  /** A new server run: a fresh aftermath (over the same declined and vetted records) hears every record from now on. */
  const restart = () => {
    after = makeAftermath();
    return after;
  };
  return {
    deps, aftermathRegistry, base, dir, real, folder, clip, engine, pid: engine.projectId, asset, control, vetted, declined, unconfined, auto, roots, commits, writeRoots, protectedIds, sessionBranches, snapshot, read, rewrite, consider, second, tick, setOnSnapshot, serverData, logs, useCache, history, told, restart,
    /** The aftermath of this server run (`restart` makes a new one). */
    get after() {
      return after;
    },
  };
}


export type S = Awaited<ReturnType<typeof setup>>;
