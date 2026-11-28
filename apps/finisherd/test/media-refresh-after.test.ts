// 6E plan Task 29: what follows an automatic refresh (`media/refresh-after.ts`): the notice, the
// status list, an undo that restores the old file and declines the new one, the old caches
// pinned while the refresh can be undone and the new content's caches queued. Real files in a
// temp folder, the real engine and probe (`support/refresh-harness.ts`).
import { mkdirSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import { type ProxyParams, SCHEMA_VERSION } from "@finisher/core-types";
import { MediaCache, probe } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { describe, expect, test, vi } from "vitest";
import { MEDIA_CAPABILITIES } from "../src/jobs/kinds/media.capabilities.ts";
import type { MediaCacheService } from "../src/media/cache.ts";
import { fileHolds, REFRESH_AUTHOR } from "../src/media/refresh.ts";
import { mediaWiring } from "../src/media/wiring.ts";
import { makeProjectRegistry } from "../src/projects.ts";
import { writeEntry } from "./support/media-entry.ts";
import { inProject, makeAv1Fixture, projectLocation } from "./support/media.ts";
import { setup, useRefreshHarness, work, type S } from "./support/refresh-harness.ts";

useRefreshHarness();

/** A refreshed project: the clip rewritten 5 s long and refreshed on its own. */
async function refreshed(s: S) {
  const was = await s.read();
  s.rewrite({ seconds: 5 });
  const [r] = await s.consider();
  if (r === undefined || !("refreshed" in r)) throw new Error(`expected a refresh, got ${JSON.stringify(r)}`);
  return { was, txId: r.refreshed.txId, to: r.refreshed.fingerprint };
}

/** The undo a person's rollback of the refresh would record: on the refresh's own stack. */
const undoRefresh = (s: S, txId = "u1") => s.history("undo", { txId, author: "test", stack: REFRESH_AUTHOR });

/** Every file under `dir`, recursively. */
function filesUnder(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? filesUnder(p) : [p];
  });
}

describe("after an automatic refresh", () => {
  test("auto_refresh_notice_and_status", async () => {
    const s = await setup();
    s.after.opened(s.pid);
    const { txId } = await refreshed(s);
    // One notice: the file's name, the durations, never its path.
    const notices = s.logs.filter((l) => l.startsWith(`asset ${s.asset} refreshed`));
    expect(notices).toEqual([`asset ${s.asset} refreshed: its file changed on disk; duration 4 → 5 (clip.mp4)`]);
    expect(s.logs.join("\n")).not.toContain(s.real);
    // `fin status`'s list: the `system:refresh` record, since the project opened.
    expect(s.after.list(s.pid)).toEqual([{ asset: s.asset, refreshedAt: expect.any(Number), txId, branch: "main" }]);
    // A person's own edit is not listed; the list starts again when the project opens again.
    s.after.opened(s.pid);
    expect(s.after.list(s.pid)).toEqual([]);
  }, 60_000);

  test("undo_restores_old_fingerprint_and_streams", async () => {
    const s = await setup();
    const { was, to } = await refreshed(s);
    expect((await s.read()).fingerprint).toBe(to);
    const undone = await undoRefresh(s);
    expect(undone.committed).toHaveLength(1);
    expect(await s.read()).toEqual(was);
  }, 60_000);

  test("undo_declines_that_fingerprint", async () => {
    const s = await setup();
    const { was, to } = await refreshed(s);
    await undoRefresh(s);
    expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
    // The asset reads changed again (the file on disk is the new one), and is not refreshed to it
    // again nor offered: nothing committed.
    expect(await fileHolds(s.clip, was.fingerprint)).toBe(false);
    const commits = s.commits.length;
    expect(await s.consider()).toEqual([{ asset: s.asset, declined: true }]);
    expect(s.commits).toHaveLength(commits);
    expect(await s.auto.changedOn(s.pid, "main")).toEqual([]);
    expect((await s.read()).fingerprint).toBe(was.fingerprint);
  }, 60_000);

  test("undo_declines_a_refresh_from_before_a_restart", async () => {
    const s = await setup();
    const { to } = await refreshed(s);
    // A new server run: the aftermath never saw the refresh; the vetted row it moved tells it.
    const { RefreshAftermath } = await import("../src/media/refresh-after.ts");
    const fresh = new RefreshAftermath({ cache: () => undefined, declined: s.declined, vetted: s.vetted, log: () => undefined });
    const r = JSON.parse(await s.engine.undo(JSON.stringify({ txId: "u2", author: "test", branch: "main", stack: REFRESH_AUTHOR }))) as { committed: never[] };
    for (const c of r.committed) fresh.committed(s.pid, c);
    expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
  }, 60_000);

  test("old_caches_pinned_until_undo_closes", async () => {
    const s = await setup();
    const cache = await MediaCache.open(s.serverData);
    try {
      s.useCache(cache);
      const was = await s.read();
      const out = join(s.base, "job-out");
      mkdirSync(out);
      const old = writeEntry(out, was.fingerprint, { "p.bin": "old" });
      await cache.commit(out, old, []);
      const { txId } = await refreshed(s);
      expect(await cache.pinsOf(old)).toEqual([`refresh:${txId}`]);
      expect(s.after.holds(txId)).toBe(true);
      // Held against eviction while the refresh can be undone.
      await cache.gc(0);
      expect(await cache.lookup(old)).not.toBeNull();
      // Undone: the pin goes.
      await undoRefresh(s);
      await vi.waitFor(async () => expect(await cache.pinsOf(old)).toEqual([]));
      expect(s.after.holds(txId)).toBe(false);
    } finally {
      await cache.close();
    }
  }, 60_000);

  test("old_caches_released_when_the_asset_is_removed", async () => {
    const s = await setup();
    const cache = await MediaCache.open(s.serverData);
    try {
      s.useCache(cache);
      const was = await s.read();
      const out = join(s.base, "job-out");
      mkdirSync(out);
      const old = writeEntry(out, was.fingerprint, { "p.bin": "old" });
      await cache.commit(out, old, []);
      const { txId } = await refreshed(s);
      expect(await cache.pinsOf(old)).toEqual([`refresh:${txId}`]);
      // The asset's items go first (an asset in use cannot be removed), then the asset.
      const snap = (await s.snapshot()) as unknown as { rev: number; project: { timelines: Array<{ tracks: Array<{ items: Array<{ id: string }> }> }> } };
      const items = snap.project.timelines.flatMap((t) => t.tracks.flatMap((tr) => tr.items.map((i) => i.id)));
      const t = { txId: "t-rm", author: "test", branch: "main", baseRev: snap.rev, schemaVersion: SCHEMA_VERSION, ops: [...items.map((id) => ({ op: "item.delete", item: id, mode: "lift" })), { op: "asset.remove", id: s.asset }] };
      const done = JSON.parse(await s.engine.commit(JSON.stringify(t)));
      s.after.committed(s.pid, done);
      await vi.waitFor(async () => expect(await cache.pinsOf(old)).toEqual([]));
    } finally {
      await cache.close();
    }
  }, 60_000);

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
    // A real AV1 file in the project (`media-proxy.test.ts`' fixture), and a capability answer with software AV1.
    const file = join(sd, "p", "m.mp4");
    makeAv1Fixture(file, 12, "160x90");
    const report = { codecs: { video: [{ codec: "av1", decode: "software", encode: "software", backends: ["dav1d", "svt-av1"] }] }, gpu: null, worker: { version: "0", renderVersion: 2 } };
    const submitted: ProxyParams[] = [];
    const engine = {
      submit: (_: unknown, req: { kind: string; params: unknown }) =>
        Effect.sync(() => {
          if (req.kind === MEDIA_CAPABILITIES) return { id: "caps", state: "queued" } as JobView;
          submitted.push(req.params as ProxyParams);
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
      // The file probed for its fields; then rewritten longer, as a refresh finds it.
      const probed = async () => {
        const p = JSON.parse(await probe(file)) as { fingerprint: string; duration: string; video: unknown; audio?: unknown };
        return { fingerprint: p.fingerprint, duration: p.duration, video: p.video, ...(p.audio == null ? {} : { audio: p.audio }) };
      };
      const first = await probed();
      const location = projectLocation(inProject(join(sd, "p"), file));
      const added = await Effect.runPromise(r.commit(projectId, { txId: "t1", author: "test", branch: "main", baseRev: 0, schemaVersion: SCHEMA_VERSION, ops: [{ op: "asset.add", id: "$a", kind: "media", location, ...first }] }));
      const asset = added.bindings["$a"]!;
      await vi.waitFor(() => expect(submitted.map((p) => p.fingerprint), wiringLog.join("\n")).toEqual([first.fingerprint]), { timeout: 10_000 });
      // The refresh's `asset.update`: the new content gets its proxy in the background, as a new asset would.
      makeAv1Fixture(file, 24, "160x90");
      const second = await probed();
      await Effect.runPromise(r.commit(projectId, { txId: "t2", author: REFRESH_AUTHOR, branch: "main", baseRev: added.rev, schemaVersion: SCHEMA_VERSION, ops: [{ op: "asset.update", id: asset, kind: "media", location, ...second }] }));
      await vi.waitFor(() => expect(submitted.map((p) => p.fingerprint)).toEqual([first.fingerprint, second.fingerprint]), { timeout: 10_000 });
      expect(submitted[1]).toMatchObject({ tier: "1080", projectId, branch: "main" });
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  }, 60_000);
});
