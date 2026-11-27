// Refresh through `asset.update` (6E plan Task 26, OD2a): over a real project engine and the real
// probe, with real files in a temp folder. A changed original is refreshed by one committed
// `asset.update` naming the asset's own location; each of `asset.update`'s refusals commits
// nothing and comes back as `ASSET_UPDATE_INVALID` with its reason and details, for Task 28's
// notice; any other error is an error, never a fallback.
import { readFileSync, mkdtempSync, rmSync, unlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { FinError, type Principal } from "@finisher/contracts";
import { Engine, probe, testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { toFinError } from "../src/errors.ts";
import { type RefreshDeps, type RefreshOutcome, type RefreshRequest, refreshOp } from "../src/media/refresh-op.ts";

let work: string;
const engines: Engine[] = [];

beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-refresh-"));
});
afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
/** The linked folder at `work` the fixtures' files are named below (arch D40). */
const WORK_FOLDER = "01jf0000000000000000000wk2";

interface AssetJson {
  readonly kind: string;
  readonly location: unknown;
  readonly fingerprint: string;
  readonly duration?: string;
  readonly video?: { readonly width: number; readonly rate: string; readonly rotation?: number };
  readonly audio?: { readonly sampleRate: number; readonly channels: number };
}

type Fixture = { readonly seconds?: number; readonly fps?: number; readonly audio?: boolean; readonly sampleRate?: number };

/**
 * A project whose asset is a 4 s, 25 fps clip with 48 kHz stereo audio (`recorded` overrides the
 * fields the record holds), shown by one clip reading its first `uses` seconds.
 */
async function setup(opts: { readonly recorded?: (p: Record<string, unknown>) => Record<string, unknown>; readonly uses?: string } = {}) {
  const serverData = mkdtempSync(join(work, "sd-"));
  const dir = join(mkdtempSync(join(work, "proj-")), "p");
  const clip = join(work, `clip-${engines.length}.mp4`);
  testHooks!.writeFixtureMp4(clip, { seconds: 4, fps: 25, audio: true, sampleRate: 48_000 });
  const p = JSON.parse(await probe(clip)) as Record<string, unknown>;
  const engine = await Engine.create(serverData, dir, "P", "25");
  engines.push(engine);
  const fields = { duration: p.duration, video: p.video, audio: p.audio };
  const add = { op: "asset.add", id: "$a", kind: "media", location: { root: { kind: "folder", id: WORK_FOLDER }, path: basename(clip) }, fingerprint: p.fingerprint, ...(opts.recorded?.(fields) ?? fields) };
  const { bindings } = JSON.parse(await engine.commit(tx("t-add", 0, [add]))) as { bindings: Record<string, string> };
  const asset = bindings["$a"]!;
  const snap0 = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { timelines: Array<{ id: string }> } };
  await engine.commit(
    tx("t-use", snap0.rev, [
      { op: "track.add", id: "$tr", timeline: snap0.project.timelines[0]!.id, kind: "video" },
      { op: "item.insert", id: "$i1", track: "$tr", at: "0", duration: opts.uses ?? "1", mode: "overwrite", kind: "clip", asset, sourceIn: "0" },
    ]),
  );
  const projects = { isOpen: () => true, dirOf: () => dir, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as ChainProjects;
  const commits: unknown[] = [];
  /** Runs before each commit the refresh makes (a concurrent edit, in a test). */
  let before: (() => Promise<void>) | undefined;
  /** Rewrites the head the refresh reads (a schema-8 record, in a test). */
  let view: ((snap: { project: { assets: Record<string, Record<string, unknown>> } }) => void) | undefined;
  /** Answers the refresh's commit instead of the engine (an error, in a test). */
  let answer: FinError | undefined;
  const deps: RefreshDeps = {
    registry: {
      resolveBranch: (_: string, b: string) => Effect.succeed(b),
      snapshot: (_: string, b: string) =>
        Effect.tryPromise({
          try: async () => {
            const snap = JSON.parse(await engine.snapshot(b));
            view?.(snap);
            return snap;
          },
          catch: toFinError,
        }),
      commit: (_: string, t: unknown, _g: unknown, meta: unknown) =>
        Effect.tryPromise({
          try: async () => {
            await before?.();
            if (answer !== undefined) throw answer;
            commits.push(t);
            return JSON.parse(await engine.commit(JSON.stringify(t), undefined, meta === undefined ? undefined : JSON.stringify(meta)));
          },
          catch: toFinError,
        }),
      dirOf: () => dir,
      rootsOf: () => ({ project: dir, libraries: {}, folders: { [WORK_FOLDER]: work } }),
    },
    projects,
  } as unknown as RefreshDeps;
  const snapshot = async () => JSON.parse(await engine.snapshot("main")) as { rev: number; project: { assets: Record<string, AssetJson> } };
  const read = async (): Promise<AssetJson> => (await snapshot()).project.assets[asset]!;
  const seen = (await read()).fingerprint;
  const req = (over: Partial<RefreshRequest> = {}): RefreshRequest => ({ projectId: engine.projectId, branch: "main", asset, fingerprint: seen, author: "test", ...over });
  const run = (over: Partial<RefreshRequest> = {}) => Effect.runPromise(refreshOp(deps, req(over))) as Promise<RefreshOutcome>;
  const fail = (over: Partial<RefreshRequest> = {}) => Effect.runPromise(Effect.flip(refreshOp(deps, req(over)))) as Promise<FinError>;
  /** Rewrites the asset's file on disk. */
  const rewrite = (f: Fixture) => testHooks!.writeFixtureMp4(clip, { seconds: 4, fps: 25, audio: true, sampleRate: 48_000, ...f });
  const setBefore = (f: (() => Promise<void>) | undefined) => {
    before = f;
  };
  const setView = (f: typeof view) => {
    view = f;
  };
  const setAnswer = (e: FinError | undefined) => {
    answer = e;
  };
  return { engine, clip, asset, seen, read, snapshot, run, fail, rewrite, commits, setBefore, setView, setAnswer };
}

/** A refusal: nothing committed, `ASSET_UPDATE_INVALID` with `reason`. */
async function refusedWith(s: Awaited<ReturnType<typeof setup>>, reason: string): Promise<Record<string, unknown>> {
  const before = await s.snapshot();
  const out = await s.run();
  expect(out).toMatchObject({ refused: { code: "ASSET_UPDATE_INVALID" } });
  const e = (out as { refused: FinError }).refused;
  const details = e.details as Record<string, unknown>;
  expect(details).toMatchObject({ asset: s.asset, reason });
  const after = await s.snapshot();
  expect(after.rev).toBe(before.rev);
  expect(after.project.assets[s.asset]).toEqual(before.project.assets[s.asset]);
  return details;
}

describe("refreshOp (6E Task 26)", () => {
  test("refresh_commits_asset_update_same_id_same_path", async () => {
    const s = await setup();
    const was = await s.read();
    s.rewrite({ seconds: 5 });
    const out = await s.run();
    const now = await s.read();
    expect(out).toMatchObject({ refreshed: true, asset: s.asset, fingerprint: now.fingerprint });
    expect(now.fingerprint).not.toBe(was.fingerprint);
    expect(now.location).toEqual(was.location);
    expect(now.duration).toBe("5");
    // One record of one op: `asset.update` naming the asset's own location, by the caller.
    expect(s.commits).toHaveLength(1);
    const t = s.commits[0] as { author: string; ops: Array<{ op: string; id: string; location: unknown }> };
    expect(t.author).toBe("test");
    expect(t.ops).toHaveLength(1);
    expect(t.ops[0]).toMatchObject({ op: "asset.update", id: s.asset, location: was.location });
  }, 60_000);

  test("refresh_undo_restores_old_fingerprint_and_streams", async () => {
    const s = await setup();
    const was = await s.read();
    s.rewrite({ seconds: 5, sampleRate: 44_100 });
    await s.run();
    expect((await s.read()).audio?.sampleRate).toBe(44_100);
    await s.engine.undo(JSON.stringify({ txId: "u1", author: "test", branch: "main" }));
    expect(await s.read()).toEqual(was);
  }, 60_000);

  test("too_short_refused", async () => {
    const s = await setup({ uses: "3" });
    s.rewrite({ seconds: 2 });
    const d = await refusedWith(s, "tooShort");
    expect(d).toMatchObject({ needed: "3", got: "2" });
    expect(d.items).toHaveLength(1);
  }, 60_000);

  test("kind_change_refused", async () => {
    const s = await setup();
    testHooks!.writeFixture("png", s.clip);
    await refusedWith(s, "kindChanged");
  }, 60_000);

  test("frame_rate_change_refused", async () => {
    const s = await setup();
    s.rewrite({ fps: 30 });
    const d = await refusedWith(s, "frameRateChanged");
    expect(d).toMatchObject({ from: "25", to: "30" });
  }, 60_000);

  // The fixtures write one picture size and one channel count, so the record holds another.
  test("layout_change_refused: dimensions", async () => {
    const s = await setup({ recorded: (f) => ({ ...f, video: { ...(f.video as object), width: 640 } }) });
    s.rewrite({ seconds: 5 });
    expect(await refusedWith(s, "layoutChanged")).toMatchObject({ what: "dimensions" });
  }, 60_000);

  test("layout_change_refused: rotation", async () => {
    const s = await setup();
    testHooks!.writeFixture("mp4-r90", s.clip);
    // The portrait fixture is 2 s; the clip reads 1 s of it.
    expect(await refusedWith(s, "layoutChanged")).toMatchObject({ what: "rotation" });
  }, 60_000);

  test("layout_change_refused: channelLayout", async () => {
    const s = await setup({ recorded: (f) => ({ ...f, audio: { ...(f.audio as object), channels: 1 } }) });
    s.rewrite({ seconds: 5 });
    expect(await refusedWith(s, "layoutChanged")).toMatchObject({ what: "channelLayout" });
  }, 60_000);

  test("streams_missing_refused", async () => {
    const s = await setup();
    s.rewrite({ audio: false });
    const d = await refusedWith(s, "streamsMissing");
    expect(d.streams).toEqual(["audio"]);
  }, 60_000);

  test("same_content_is_unchanged", async () => {
    const s = await setup();
    const before = await s.snapshot();
    expect(await s.run()).toEqual({ unchanged: true, asset: s.asset, rev: before.rev });
    expect(s.commits).toHaveLength(0);
    expect((await s.snapshot()).rev).toBe(before.rev);
  }, 60_000);

  test("sample_rate_change_commits", async () => {
    const s = await setup();
    s.rewrite({ sampleRate: 44_100 });
    expect(await s.run()).toMatchObject({ refreshed: true });
    expect((await s.read()).audio?.sampleRate).toBe(44_100);
  }, 60_000);

  test("other_code_is_not_a_fallback", async () => {
    const s = await setup();
    unlinkSync(s.clip);
    const before = await s.snapshot();
    const e = await s.fail();
    expect(e.code).not.toBe("ASSET_UPDATE_INVALID");
    expect((await s.snapshot()).rev).toBe(before.rev);
  }, 60_000);

  test("changed_again_before_commit_refused", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    // The caller saw another fingerprint than the record's: nothing is probed or committed.
    const stale = await s.fail({ fingerprint: "fp2:0000000000000000000000000000000000000000000000000000000000000000" });
    expect(stale).toMatchObject({ code: "INVALID_REQUEST", details: { asset: s.asset, reason: "changed" } });
    expect(s.commits).toHaveLength(0);
    // Another refresh commits between this one's read and its commit: refused, never over it.
    const was = await s.read();
    s.setBefore(async () => {
      s.setBefore(undefined);
      const other = join(work, `other-${basename(s.clip)}`);
      testHooks!.writeFixtureMp4(other, { seconds: 6, fps: 25, audio: true, sampleRate: 48_000 });
      const p = JSON.parse(await probe(other)) as Record<string, unknown>;
      const head = await s.snapshot();
      const update = { op: "asset.update", id: s.asset, kind: "media", location: was.location, fingerprint: p.fingerprint, duration: p.duration, video: p.video, audio: p.audio };
      await s.engine.commit(tx("t-other", head.rev, [update]));
    });
    const raced = await s.fail();
    expect(raced).toMatchObject({ code: "INVALID_REQUEST", details: { asset: s.asset, reason: "changed" } });
    expect((await s.read()).duration).toBe("6");
  }, 60_000);

  test("other_code_at_the_commit_is_not_a_fallback", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    // Another code, and asset.update's code with a reason no refresh knows: errors, never `refused`.
    const other = new FinError({ code: "CONFLICT", message: "same param", details: { reason: "SAME_PARAM" } });
    s.setAnswer(other);
    expect(await s.fail()).toMatchObject({ code: "CONFLICT" });
    const unknown = new FinError({ code: "ASSET_UPDATE_INVALID", message: "new", details: { asset: s.asset, reason: "somethingNew" } });
    s.setAnswer(unknown);
    expect(await s.fail()).toMatchObject({ code: "ASSET_UPDATE_INVALID", details: { reason: "somethingNew" } });
  }, 60_000);

  test("legacy_asset_is_refused_before_probing", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    // A schema-8 record upcast to a legacy location with its fp1: a client may not write that
    // root (fin-core `legacyRoot`), so the refresh says how to point it at its file instead.
    s.setView((snap) => {
      const a = snap.project.assets[s.asset]!;
      a.location = { root: { kind: "legacy" }, path: s.clip };
      a.fingerprint = "fp1:00";
    });
    const e = await s.fail({ fingerprint: "fp1:00" });
    expect(e).toMatchObject({ code: "ASSET_CHANGED", details: { asset: s.asset, reason: "legacy" } });
    expect(e.fix).toContain("fin asset update");
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("a_moved_head_with_the_asset_unchanged_commits_on_the_new_head", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    s.setBefore(async () => {
      s.setBefore(undefined);
      const head = (await s.snapshot()) as unknown as { rev: number; project: { timelines: Array<{ id: string }> } };
      await s.engine.commit(tx("t-unrelated", head.rev, [{ op: "track.add", id: "$t2", timeline: head.project.timelines[0]!.id, kind: "audio" }]));
    });
    expect(await s.run()).toMatchObject({ refreshed: true });
    expect((await s.read()).duration).toBe("5");
  }, 60_000);

  test("a_blake3_record_of_the_same_file_is_unchanged", async () => {
    const s = await setup();
    const p = JSON.parse(await probe(s.clip)) as { contentHash?: string };
    expect(p.contentHash).toMatch(/^blake3:/);
    s.setView((snap) => {
      snap.project.assets[s.asset]!.fingerprint = p.contentHash;
    });
    expect(await s.run({ fingerprint: p.contentHash! })).toMatchObject({ unchanged: true });
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("a_callers_principal_bounds_the_probe", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    // A credential limited to the project reaches its folder only, not the linked folder the file is in.
    const limited = { kind: "agent", id: "a1", scopes: [], projects: [s.engine.projectId], branches: "*", human: false } as unknown as Principal;
    expect(await s.fail({ principal: limited })).toMatchObject({ code: "PATH_NOT_ALLOWED" });
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("no_refresh_op_in_the_model", () => {
    const schemaFile = fileURLToPath(new URL("../../../packages/core-types/schema/fin-core.schema.json", import.meta.url));
    const text = readFileSync(schemaFile, "utf8");
    const schema = JSON.parse(text) as { "x-schemaVersion": number };
    expect(text).not.toContain('"asset.refresh"');
    expect(text).toContain('"asset.update"');
    expect(SCHEMA_VERSION).toBe(schema["x-schemaVersion"]);
  });
});
