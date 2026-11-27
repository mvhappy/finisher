// Automatic refresh on vetted paths (6E plan Task 27): over a real project engine, the real probe
// and the real vetted-originals record, with real files in a temp folder. A vetted original that
// changed on disk is refreshed on its own only when every condition holds; each failed condition
// commits nothing and lists the asset with its reason (Task 28's list).
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, symlinkSync, unlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { SCHEMA_VERSION, type FormatTemplate } from "@finisher/core-types";
import { Engine, probe, templateFind, testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { toFinError } from "../src/errors.ts";
import { exportPreflightOf } from "../src/media/preflight.ts";
import { AutoRefresh, type AutoRefreshDeps, changedOfJob, type Considered, REFRESH_AUTHOR } from "../src/media/refresh.ts";
import { fileIdOf, UnconfinedSessions, VettedOriginals } from "../src/media/vetted.ts";
import { agentWritePlaces, cliWritePlaces, refreshPolicy } from "../src/media/refresh-wiring.ts";
import { BranchLineage } from "../src/agent/reach.ts";

let work: string;
const engines: Engine[] = [];
const stores: ControlStore[] = [];

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-autorefresh-")));
});
afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
  for (const c of stores.splice(0)) c.close();
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
/** The linked folder the fixtures' files are named below (arch D40). */
const FOLDER = "01jf0000000000000000000wk3";

interface AssetJson {
  readonly kind: string;
  readonly location: unknown;
  readonly fingerprint: string;
  readonly duration?: string;
}

type Fixture = { readonly seconds?: number; readonly fps?: number; readonly audio?: boolean; readonly sampleRate?: number };

interface Setup {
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
async function setup(opts: Setup = {}) {
  const base = realpathSync(mkdtempSync(join(work, "case-")));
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
  if (opts.vet !== false) {
    vetted.refreshed(engine.projectId, asset, { path: realpathSync(clip), fileId: (await fileIdOf(clip))!, fingerprint: p.fingerprint as string, by: "person" });
  }
  now += 1_000;
  const roots = { project: dir, libraries: {}, folders: { [FOLDER]: folder } };
  const commits: Array<{ author: string; ops: Array<Record<string, unknown>> }> = [];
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
      commit: (_: string, t: { author: string; ops: Array<Record<string, unknown>> }, _g: unknown, meta: unknown) =>
        Effect.tryPromise({
          try: async () => {
            const done = JSON.parse(await engine.commit(JSON.stringify(t), undefined, meta === undefined ? undefined : JSON.stringify(meta)));
            // Only what committed: a refused commit records nothing.
            commits.push(t);
            return done;
          },
          catch: toFinError,
        }),
      dirOf: () => dir,
      rootsOf: () => roots,
    },
    projects,
    vetted,
    unconfined,
    writeRoots: async () => writeRoots,
    protectedBranches: () => protectedIds,
    inSession: (_: string, b: string) => Effect.succeed(sessionBranches.includes(b)),
    clock,
  } as unknown as AutoRefreshDeps;
  const auto = new AutoRefresh(deps);
  const snapshot = async () => JSON.parse(await engine.snapshot("main")) as { rev: number; project: { assets: Record<string, AssetJson> } };
  const read = async (): Promise<AssetJson> => (await snapshot()).project.assets[asset]!;
  const rewrite = (f: Fixture) => testHooks!.writeFixtureMp4(clip, { seconds: 4, fps: 25, audio: true, sampleRate: 48_000, ...f });
  const consider = () => auto.consider(engine.projectId, "main", [asset]);
  const tick = (ms = 1_000) => {
    now += ms;
  };
  return { base, dir, real, folder, clip, engine, pid: engine.projectId, asset, control, vetted, unconfined, auto, roots, commits, writeRoots, protectedIds, sessionBranches, snapshot, read, rewrite, consider, tick, setOnSnapshot };
}

type S = Awaited<ReturnType<typeof setup>>;

/** Nothing committed, the asset listed with `reason` (and what else `details` names). */
async function listedWith(s: S, reason: string, details?: Record<string, unknown>): Promise<Considered> {
  const before = await s.snapshot();
  const out = await s.consider();
  expect(out).toHaveLength(1);
  const one = out[0]!;
  expect(one).toMatchObject({ asset: s.asset, listed: expect.arrayContaining([expect.objectContaining({ reason, ...(details === undefined ? {} : { details: expect.objectContaining(details) }) })]) });
  const after = await s.snapshot();
  expect(after.rev).toBe(before.rev);
  expect(after.project.assets[s.asset]).toEqual(before.project.assets[s.asset]);
  expect(s.commits).toHaveLength(0);
  expect(s.auto.listed(s.pid)).toEqual([expect.objectContaining({ asset: s.asset, branch: "main", fingerprint: before.project.assets[s.asset]!.fingerprint, reasons: (one as { listed: unknown }).listed })]);
  return one;
}

describe("automatic refresh (6E Task 27)", () => {
  test("auto_refresh_when_every_condition_holds", async () => {
    const s = await setup();
    const was = await s.read();
    s.rewrite({ seconds: 5 });
    const out = await s.consider();
    const now = await s.read();
    expect(out).toEqual([{ asset: s.asset, refreshed: expect.objectContaining({ fingerprint: now.fingerprint }) }]);
    expect(now.fingerprint).not.toBe(was.fingerprint);
    expect(now.location).toEqual(was.location);
    expect(now.duration).toBe("5");
    // One `asset.update` on the asset's own location, by `system:refresh`.
    expect(s.commits).toHaveLength(1);
    expect(s.commits[0]!.author).toBe(REFRESH_AUTHOR);
    expect(s.commits[0]!.ops).toEqual([expect.objectContaining({ op: "asset.update", id: s.asset, location: was.location })]);
    // The row moved to the new file; the asset is not listed.
    expect(s.vetted.get(s.pid, s.asset)).toMatchObject({ fingerprint: now.fingerprint, how: "refresh", by: "system", path: realpathSync(s.clip) });
    expect(s.auto.listed(s.pid)).toEqual([]);
    // Considered again: nothing to do.
    expect(await s.consider()).toEqual([{ asset: s.asset, unchanged: true }]);
    expect(s.commits).toHaveLength(1);
  }, 60_000);

  test("no_vetted_row", async () => {
    const s = await setup({ vet: false });
    s.rewrite({ seconds: 5 });
    await listedWith(s, "noVettedRow");
  }, 60_000);

  test("a row of another fingerprint is no vetted row", async () => {
    const s = await setup({ recorded: (f) => f });
    s.rewrite({ seconds: 5 });
    // The row names the old file; the record moved on (a person's own update) to another.
    s.control.db.prepare("UPDATE vetted_originals SET fingerprint = ? WHERE asset = ?").run("fp2:" + "0".repeat(64), s.asset);
    await listedWith(s, "noVettedRow");
  }, 60_000);

  test("path_in_an_agent_write_root", async () => {
    const s = await setup({ place: "shared" });
    s.writeRoots.push(realpathSync(join(s.dir, "workspace")));
    s.rewrite({ seconds: 5 });
    await listedWith(s, "agentWriteRoot");
  }, 60_000);

  test("unconfined_session_since_vetting", async () => {
    const s = await setup();
    s.unconfined.seen("01jf00000000000000000sess1");
    s.unconfined.ended("01jf00000000000000000sess1");
    s.rewrite({ seconds: 5 });
    await listedWith(s, "unconfinedSession");
  }, 60_000);

  test("an unconfined session before vetting does not hold it", async () => {
    const s = await setup();
    // Vetted again after the session ran (a later probe and add).
    s.unconfined.seen("01jf00000000000000000sess2");
    s.unconfined.ended("01jf00000000000000000sess2");
    s.tick();
    const fp = (await s.read()).fingerprint;
    s.vetted.refreshed(s.pid, s.asset, { path: realpathSync(s.clip), fileId: (await fileIdOf(s.clip))!, fingerprint: fp, by: "person" });
    s.rewrite({ seconds: 5 });
    expect(await s.consider()).toEqual([expect.objectContaining({ refreshed: expect.anything() })]);
  }, 60_000);

  test("frame_rate_changed", async () => {
    const s = await setup();
    s.rewrite({ fps: 30 });
    await listedWith(s, "frameRateChanged", { from: "25", to: "30" });
    // What a person could not take either: not refreshable.
    expect(await Effect.runPromise(s.auto.refreshable(s.pid, "main", [s.asset]))).toEqual({ [s.asset]: "no" });
  }, 60_000);

  test("channel_layout_changed", async () => {
    // The fixtures write stereo only, so the record holds mono.
    const s = await setup({ recorded: (f) => ({ ...f, audio: { ...(f.audio as object), channels: 1 } }) });
    s.rewrite({ seconds: 5 });
    await listedWith(s, "channelLayoutChanged", { from: 1, to: 2 });
  }, 60_000);

  test("an audio rate change is a person's to take", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5, sampleRate: 44_100 });
    await listedWith(s, "audioRateChanged", { from: 48_000, to: 44_100 });
    expect(await Effect.runPromise(s.auto.refreshable(s.pid, "main", [s.asset]))).toEqual({ [s.asset]: "auto" });
  }, 60_000);

  test("stream_added_or_removed", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5, audio: false });
    await listedWith(s, "streamsChanged", { from: ["video", "audio"], to: ["video"] });
  }, 60_000);

  test("track_kind_mismatch", async () => {
    // A video track plays the asset; its file is now audio only.
    const s = await setup();
    testHooks!.writeFixture("m4a", s.clip);
    await listedWith(s, "streamsChanged", { to: ["audio"] });
  }, 60_000);

  test("media_kind_changed", async () => {
    const s = await setup();
    testHooks!.writeFixture("png", s.clip);
    await listedWith(s, "mediaKindChanged", { from: "media", to: "image" });
  }, 60_000);

  test("duration_short_of_a_used_range", async () => {
    const s = await setup({ uses: "3" });
    s.rewrite({ seconds: 2 });
    await listedWith(s, "refused", { code: "ASSET_UPDATE_INVALID", reason: "tooShort", needed: "3", got: "2" });
  }, 60_000);

  test("link_changed_on_the_way", async () => {
    const s = await setup({ place: "linked" });
    // The folder's link now leads to another folder, holding another file of the same name.
    const other = join(s.base, "real2");
    mkdirSync(other);
    copyFileSync(s.clip, join(other, "clip.mp4"));
    testHooks!.writeFixtureMp4(join(other, "clip.mp4"), { seconds: 5, fps: 25, audio: true, sampleRate: 48_000 });
    unlinkSync(s.folder);
    symlinkSync(other, s.folder);
    await listedWith(s, "linkChanged");
  }, 60_000);

  test("a link swapped after the checks: the vetted path is probed, not the link's (review B1)", async () => {
    const s = await setup({ place: "linked" });
    s.rewrite({ seconds: 5 });
    const other = join(s.base, "agent");
    mkdirSync(other);
    testHooks!.writeFixtureMp4(join(other, "clip.mp4"), { seconds: 6, fps: 25, audio: true, sampleRate: 48_000 });
    // The second head read is `refreshOp`'s, after the checks and before its probe.
    s.setOnSnapshot((n) => {
      if (n !== 2) return;
      unlinkSync(s.folder);
      symlinkSync(other, s.folder);
    });
    expect(await s.consider()).toEqual([expect.objectContaining({ refreshed: expect.anything() })]);
    expect((await s.read()).duration).toBe("5");
  }, 60_000);

  test("the file replaced while it was probed is held (review B1)", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    const next = join(s.real, "next.mp4");
    s.setOnSnapshot((n) => {
      if (n !== 2) return;
      testHooks!.writeFixtureMp4(next, { seconds: 5, fps: 25, audio: true, sampleRate: 48_000 });
      renameSync(next, s.clip);
    });
    await listedWith(s, "linkChanged", { during: "probe" });
  }, 60_000);

  test("a path that passes through a write place is held, wherever it leads", async () => {
    const s = await setup({ place: "linked" });
    s.writeRoots.push(s.folder);
    s.rewrite({ seconds: 5 });
    await listedWith(s, "agentWriteRoot");
  }, 60_000);

  test("declined_fingerprint_not_retried", async () => {
    const s = await setup();
    const next = join(s.base, "next.mp4");
    testHooks!.writeFixtureMp4(next, { seconds: 5, fps: 25, audio: true, sampleRate: 48_000 });
    const fp = (JSON.parse(await probe(next)) as { fingerprint: string }).fingerprint;
    s.control.db.prepare("UPDATE vetted_originals SET declined = ? WHERE asset = ?").run(JSON.stringify([fp]), s.asset);
    copyFileSync(next, s.clip);
    await listedWith(s, "declined", { fingerprint: fp });
  }, 60_000);

  test("crafted_project_never_refreshes", async () => {
    // A project naming a file in a temp home, with a fingerprint not its own: no row, no commit.
    const s = await setup({ vet: false, fingerprint: "fp2:" + "1".repeat(64) });
    await listedWith(s, "noVettedRow");
    expect(await s.auto.sweep(s.pid)).toEqual([]);
    expect(await Effect.runPromise(s.auto.refreshable(s.pid, "main", [s.asset]))).toEqual({ [s.asset]: "confirm" });
  }, 60_000);

  test("protected_branch_not_refreshed", async () => {
    const s = await setup();
    s.protectedIds.push("main");
    s.rewrite({ seconds: 5 });
    await listedWith(s, "protectedBranch", { branch: "main" });
  }, 60_000);

  test("agent_session_branch_not_touched", async () => {
    const s = await setup();
    s.sessionBranches.push("main");
    s.rewrite({ seconds: 5 });
    await listedWith(s, "agentSessionBranch", { branch: "main" });
  }, 60_000);

  test("a job's ASSET_CHANGED considers only a file that changed (re-check)", async () => {
    const s = await setup({ vet: false });
    // The model moved under a job, the file did not: nothing listed.
    expect(await s.auto.consider(s.pid, "main", [s.asset], { fileChanged: true })).toEqual([]);
    expect(s.auto.listed(s.pid)).toEqual([]);
    s.rewrite({ seconds: 5 });
    expect(await s.auto.consider(s.pid, "main", [s.asset], { fileChanged: true })).toEqual([expect.objectContaining({ listed: [{ reason: "noVettedRow" }] })]);
  }, 60_000);

  test("the open's sweep refreshes a vetted original that changed, and nothing else", async () => {
    const s = await setup();
    expect(await s.auto.sweep(s.pid)).toEqual([]);
    s.rewrite({ seconds: 5 });
    const out = await s.auto.sweep(s.pid);
    expect(out).toEqual([{ asset: s.asset, refreshed: expect.anything() }]);
    expect((await s.read()).duration).toBe("5");
    // A file that is gone is offline, not changed.
    rmSync(s.clip);
    expect(await s.auto.sweep(s.pid)).toEqual([]);
  }, 60_000);

  test("render_preflight_does_not_refresh_inline", async () => {
    const s = await setup();
    const av1 = templateFind("av1-web") as FormatTemplate;
    const roots = JSON.stringify(s.roots);
    const projects = {
      onBranch: <A>(_: string, branch: string, f: (e: Engine, b: string, r: string) => Promise<string>) => Effect.tryPromise({ try: async () => JSON.parse(await f(s.engine, branch, roots)) as A, catch: toFinError }),
      dirOf: () => s.dir,
    };
    s.rewrite({ seconds: 5 });
    const before = await s.snapshot();
    const r = await Effect.runPromise(exportPreflightOf({ serverData: join(s.base, "sd"), projects, freeBytes: async () => 1e12, refresh: s.auto } as never, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1, purpose: "export" }));
    // The preflight checked the rev it read: the asset is still changed there, and auto-refreshable.
    expect(r.facts.render.rev).toBe(before.rev);
    const changed = r.report.refusals.find((x) => x.code === "ASSET_CHANGED");
    expect(changed?.details).toMatchObject({ assets: [{ asset: s.asset, refreshable: "auto" }] });
    // The refresh ran in the background: the next render sees the new rev.
    await s.auto.consider(s.pid, "main", []);
    const after = await s.snapshot();
    expect(after.rev).toBeGreaterThan(before.rev);
    expect(after.project.assets[s.asset]!.duration).toBe("5");
  }, 60_000);
});

describe("the refresh's server side (refresh-wiring.ts)", () => {
  test("a media job that met a changed original names what to consider", () => {
    const err = { code: "ASSET_CHANGED", details: { asset: "a1", reason: "changed" } };
    expect(changedOfJob({ kind: "media.matteEncode", params: { projectId: "p", branch: "b" }, error: err })).toEqual({ projectId: "p", branch: "b", assets: ["a1"] });
    expect(changedOfJob({ kind: "media.render", params: { projectId: "p" }, error: { code: "ASSET_CHANGED", details: { asset: "a1", assets: [{ asset: "a1" }, { asset: "a2" }] } } })).toEqual({ projectId: "p", branch: "main", assets: ["a1", "a2"] });
    expect(changedOfJob({ kind: "media.proxy", params: { projectId: "p" }, error: { code: "ORIGINALS_MISSING", details: { asset: "a1" } } })).toBeUndefined();
    expect(changedOfJob({ kind: "agent.turn", params: { projectId: "p" }, error: err })).toBeUndefined();
    expect(changedOfJob({ kind: "media.render", params: { projectId: "p" }, error: { code: "ASSET_CHANGED", details: { assets: [null, { asset: "a3" }] } } })).toEqual({ projectId: "p", branch: "main", assets: ["a3"] });
  });

  test("an agent's write places: every project's workspace, the session folders, the sign-in stores", () => {
    expect(agentWritePlaces("/srv/data", ["/p/one", "/p/two"])).toEqual(["/p/one/workspace", "/p/two/workspace", "/srv/data/agents"]);
  });

  test("each CLI's write grant is a write place (review B2)", async () => {
    const home = join(work, "no-such-home");
    const linux = await cliWritePlaces("linux", { HOME: home });
    for (const p of [".claude", ".claude.json", ".codex", ".cache/claude-cli-nodejs", ".local/state/claude"]) expect(linux).toContain(join(home, p));
    expect(linux.some((p) => p.includes("anthropic"))).toBe(true);
    const set = await cliWritePlaces("linux", { HOME: home, CLAUDE_CONFIG_DIR: join(work, "cfg-claude"), CODEX_HOME: join(work, "cfg-codex") });
    expect(set).toEqual(expect.arrayContaining([join(work, "cfg-claude"), join(work, "cfg-codex")]));
    // A relative home is refused: the check fails, and the refresh is held (fail closed).
    await expect(cliWritePlaces("linux", { HOME: home, CLAUDE_CONFIG_DIR: "rel/claude" })).rejects.toMatchObject({ code: "PROVIDER_UNAVAILABLE" });
  });

  test("without the session tree every branch is a live session's (fail closed)", async () => {
    const projects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;
    const sessions = { get: () => undefined, recordTx: () => undefined };
    const p = refreshPolicy({ serverData: work, projectDirs: () => [], sessions, lineage: new BranchLineage(), projects, protectedBranches: () => [], cliPlaces: async () => [] });
    expect(await Effect.runPromise(p.inSession("p", "main"))).toBe(true);
    const none = refreshPolicy({ serverData: work, projectDirs: () => [], sessions: { ...sessions, tree: { liveRoots: () => [] } }, lineage: new BranchLineage(), projects, protectedBranches: () => [], cliPlaces: async () => [] });
    expect(await Effect.runPromise(none.inSession("p", "main"))).toBe(false);
    // A place that exists is named in both spellings.
    expect(await p.writeRoots()).toContain(join(work, "agents"));
  });
});
