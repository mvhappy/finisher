// Remote ingest, Task 7 (plan 2026-11-28-remote-ingest): the finish of an upload whose last byte
// came (`ingest/finish.ts`). The project folder is checked against the device's roots again,
// the destination's free space, then fin-node places the file write-once in `sources/` and the
// session is `done` with its location, or `failed` with its staging deleted. A finish a restart
// cut off is run again from the staged file, or from the temporary it was moved to; a closed
// project's finish waits for it to open. The probe of a placed file takes the upload's hash while
// the file is unchanged. The sessions are `IngestApi`'s over a real control store and staging
// root; the volumes and the device's roots are fakes; the bytes, the hashes and the placement are
// fin-node's own.
import { appendFileSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, INGEST_DEFAULTS, type Principal, SCOPES } from "@finisher/contracts";
import { LIMITS, maxBytes } from "@finisher/contracts/limits";
import { ingestDiscard, ingestFinish, ingestFinishFromTemp, ingestOpen, ingestPlacedName, ingestRemovePlaced, ingestResume, ingestWrite } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeEach, describe, expect, test } from "vitest";
import type { ChainProjects } from "../../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import type { AuditInput } from "../../src/control/audit.ts";
import { assetProbe } from "../../src/handlers-asset.ts";
import { IngestApi } from "../../src/ingest/api.ts";
import { IngestFinisher, type IngestFinisherDeps, reachOf } from "../../src/ingest/finish.ts";
import type { Volume } from "../../src/ingest/quota.ts";
import { IngestStore } from "../../src/ingest/store.ts";
import { IngestTokens } from "../../src/ingest/tokens.ts";
import { LOCAL } from "../../src/principal.ts";
import { probeLimit } from "../../src/probe.ts";
import { libraryHandlers } from "../../src/library/rpc.ts";
import { type Content, GIB, inMemory, MIB, media, silence, wav } from "../support/ingest-content.ts";
import { until } from "../support/jobs.ts";
import { closeLiveRigs, liveRig, liveRoots } from "../library/support/live.ts";

const PROJECT = "01project0000000000000000p";
const DEV: Principal = { kind: "device", id: "01device000000000000000001", scopes: [...SCOPES], projects: "*", branches: "*", human: true };
const TEMP = ".~fin-01JDZ8X9Q00000000000000000.tmp";

let tmp: string;
let projectDir: string;
let stagingDir: string;
let control: ControlStore;
let store: IngestStore;
let api: IngestApi;
let audits: AuditInput[];
let roots: string[];
let open: Set<string>;
let live: Set<string>;
let known: boolean;
let volumes: { staging: Volume; project: Volume };

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "ingest-finish-")));
  projectDir = join(tmp, "Project");
  mkdirSync(projectDir);
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
  stagingDir = join(serverData, "ingest");
  mkdirSync(stagingDir, { mode: 0o700 });
  control = openControlStore(serverData, { serverId: "sid-1", checkpoint: false });
  store = new IngestStore(control.db);
  audits = [];
  roots = [tmp];
  open = new Set([PROJECT]);
  live = new Set([DEV.id]);
  known = true;
  // One volume, with room, unless a test says otherwise.
  volumes = { staging: { free: 4096 * GIB, total: 8192 * GIB, dev: "1" }, project: { free: 4096 * GIB, total: 8192 * GIB, dev: "1" } };
  api = new IngestApi({
    control,
    store,
    tokens: new IngestTokens(),
    stagingDir,
    settings: () => ({ ...INGEST_DEFAULTS, chunkBytes: 64 * MIB, reserveBytes: 0, reservePercent: 0 }),
    now: Date.now,
    volume: async (p) => (p.startsWith(stagingDir) ? volumes.staging : volumes.project),
    storageOf: async () => "local",
    rootIdentity: async (dir) => {
      const s = statSync(dir, { bigint: true });
      return { dev: s.dev, ino: s.ino };
    },
    fingerprintAt: async () => {
      throw Object.assign(new Error("gone"), { code: "FILE_NOT_FOUND" });
    },
    placedName: ingestPlacedName,
    staging: { open: ingestOpen, discard: ingestDiscard, resume: ingestResume },
    deviceLive: (id) => live.has(id),
    audit: { append: (e) => void audits.push(e) },
  });
});

afterEach(async () => {
  await control.close();
  rmSync(tmp, { recursive: true, force: true });
});

afterAll(closeLiveRigs);

/** The chain's view of the one project: its folder, and the device's roots as the test sets them and the open project's folder. */
const projects = (): ChainProjects =>
  ({
    isOpen: (id: string) => open.has(id),
    dirOf: (id: string) => (id === PROJECT && known ? projectDir : undefined),
    allowedRoots: () => Effect.sync(() => [...roots, ...(open.has(PROJECT) ? [projectDir] : [])]),
    resolveBranch: () => Effect.succeed("main"),
    branches: () => Effect.succeed([]),
  }) as ChainProjects;

const NATIVE = { finish: ingestFinish, fromTemp: ingestFinishFromTemp, resume: ingestResume, discard: ingestDiscard, removePlaced: ingestRemovePlaced };

function finisher(over: Partial<IngestFinisherDeps> = {}): IngestFinisher {
  return new IngestFinisher({
    api,
    store,
    stagingDir,
    settings: () => ({ ...INGEST_DEFAULTS, reserveBytes: 0, reservePercent: 0 }),
    volume: async (p) => (p.startsWith(stagingDir) ? volumes.staging : volumes.project),
    reach: reachOf(projects()),
    projectOpen: (id) => open.has(id),
    deviceLive: (id) => live.has(id),
    native: NATIVE,
    ...over,
  });
}

/** Begins a session of `c` sent as `name` and writes every chunk: the session is `placing`. */
async function uploaded(c: Content, name = "clip.mp4", contentHash = c.hash): Promise<string> {
  const begun = await Effect.runPromise(api.begin(DEV, { projectId: PROJECT, name, bytes: c.size, contentHash }, { id: PROJECT, dir: projectDir }));
  if (begun.kind !== "session") throw new Error("expected a session");
  for (let off = 0; off < c.size; off += begun.chunkBytes) {
    const len = Math.min(begun.chunkBytes, c.size - off);
    const w = await ingestWrite(begun.session, off, len, c.chunkHash(off, len));
    const body = c.slice(off, len);
    for (let at = 0; at < len; at += MIB) await w.push(body.subarray(at, Math.min(len, at + MIB)));
    expect(api.chunkWritten(begun.session, off, await w.end())).toBe(off + len < c.size ? "open" : "placing");
  }
  return begun.session;
}

const sources = () => (existsSync(join(projectDir, "sources")) ? readdirSync(join(projectDir, "sources")).sort() : []);
const placedName = (c: Content, name = "clip.mp4") => ingestPlacedName(name, c.hash);
const status = (session: string) => Effect.runPromise(api.status(DEV, session));

describe("the finish", () => {
  test("finish_places_and_answers_location", async () => {
    const c = inMemory(media(300_000));
    const s = await uploaded(c);
    await finisher().placing(s);
    const name = placedName(c);
    expect(name).toMatch(/^clip-[0-9a-f]{16}\.mp4$/);
    const st = await status(s);
    expect(st).toMatchObject({ state: "done", offset: c.size, bytes: c.size });
    const result = (st as { result: Record<string, unknown> }).result;
    expect(result).toEqual({ location: { root: { kind: "project" }, path: `sources/${name}` }, path: join(projectDir, "sources", name), fingerprint: expect.stringMatching(/^fp2:[0-9a-f]{64}$/), contentHash: c.hash, bytes: c.size, displayName: "clip.mp4" });
    expect(readFileSync(join(projectDir, "sources", name)).equals(c.slice(0, c.size))).toBe(true);
    expect(sources()).toEqual([name]);
    expect(existsSync(join(stagingDir, s))).toBe(false);
    expect(audits.map((a) => a.kind)).toEqual(["ingest.begin", "ingest.done"]);
    // The placed file is recorded with its stat: the probe's hash seed.
    const st2 = statSync(join(projectDir, "sources", name), { bigint: true });
    expect(store.placed(PROJECT, `sources/${name}`)).toEqual({ projectId: PROJECT, path: `sources/${name}`, contentHash: c.hash, fingerprint: result.fingerprint, bytes: c.size, mtimeNs: String(st2.mtimeNs), dev: String(st2.dev), ino: String(st2.ino), displayName: "clip.mp4" });
  });

  test("done_result_carries_display_name (the NFC client name, in the result and ingest_placed)", async () => {
    const c = inMemory(media(5000));
    const nfd = "Відео з телефону — café.mp4".normalize("NFD");
    const s = await uploaded(c, nfd);
    await finisher().placing(s);
    const st = (await status(s)) as { state: string; result: { displayName: string; location: { path: string } } };
    expect(st.state).toBe("done");
    expect(st.result.displayName).toBe(nfd.normalize("NFC"));
    expect(st.result.location.path).toMatch(/^sources\/_{19}caf_-[0-9a-f]{16}\.mp4$/);
    expect(store.placed(PROJECT, st.result.location.path)?.displayName).toBe(nfd.normalize("NFC"));
  });

  test("reach_lost_before_finish_fails (open, its folder is a root: only a project no longer known loses reach)", async () => {
    const c = inMemory(media(5000));
    const s = await uploaded(c);
    known = false;
    await finisher().placing(s);
    expect(await status(s)).toMatchObject({ state: "failed", error: { code: "PROJECT_NOT_FOUND" } });
    expect(existsSync(join(stagingDir, s))).toBe(false);
    expect(sources()).toEqual([]);
    expect(audits.at(-1)).toMatchObject({ kind: "ingest.failed", code: "PROJECT_NOT_FOUND" });
  });

  test("disk_full_at_destination_fails_and_discards", async () => {
    const c = inMemory(media(5000));
    const s = await uploaded(c);
    volumes.project = { free: 4000, total: 8192 * GIB, dev: "2" };
    await finisher().placing(s);
    expect(await status(s)).toMatchObject({ state: "failed", error: { code: "INGEST_QUOTA" } });
    expect(store.get(s)?.error?.details).toMatchObject({ reason: "disk", needed: 5000 });
    expect(existsSync(join(stagingDir, s))).toBe(false);
    expect(sources()).toEqual([]);
    // On the staging volume the file is moved, not copied: no room is needed there.
    volumes.project = { ...volumes.staging };
    const t = await uploaded(inMemory(media(6000)));
    volumes.project = { free: 0, total: 8192 * GIB, dev: "1" };
    await finisher().placing(t);
    expect((await status(t)).state).toBe("done");
  });

  test("hash_mismatch_fails_and_discards", async () => {
    const c = inMemory(media(5000));
    const declared = inMemory(media(5000)).hash;
    const s = await uploaded(c, "clip.mp4", declared);
    await finisher().placing(s);
    expect(await status(s)).toMatchObject({ state: "failed", error: { code: "INGEST_HASH_MISMATCH" } });
    expect(store.get(s)?.error?.details).toEqual({ expected: declared, actual: c.hash });
    expect(existsSync(join(stagingDir, s))).toBe(false);
    expect(sources()).toEqual([]);
  });
});

/**
 * fin-node forgets `session` as a restart does, its staging folder kept as a crash leaves it:
 * `data` (when given) owner-only in an owner-only folder.
 */
async function forget(session: string, data?: Buffer): Promise<void> {
  await ingestDiscard(stagingDir, session);
  mkdirSync(join(stagingDir, session), { mode: 0o700 });
  if (data !== undefined) writeFileSync(join(stagingDir, session, "data"), data, { mode: 0o600 });
}

describe("a restart while placing", () => {
  test("restart_while_placing_resumes (the hasher rebuilt by ingestResume before ingestFinish)", async () => {
    const c = inMemory(media(200_000));
    const s = await uploaded(c);
    await forget(s, Buffer.from(c.slice(0, c.size)));
    const calls: string[] = [];
    const f = finisher({
      native: {
        finish: (r) => (calls.push("finish"), ingestFinish(r)),
        fromTemp: (r) => (calls.push("fromTemp"), ingestFinishFromTemp(r)),
        resume: (...a) => (calls.push("resume"), ingestResume(...a)),
        discard: ingestDiscard,
        removePlaced: ingestRemovePlaced,
      },
    });
    await f.restart();
    expect(calls).toEqual(["resume", "finish"]);
    expect(await status(s)).toMatchObject({ state: "done", result: { contentHash: c.hash } });
    expect(sources()).toEqual([placedName(c)]);
    expect(existsSync(join(stagingDir, s))).toBe(false);
  });

  test("restart_after_same_volume_move_resumes_from_temp", async () => {
    const c = inMemory(media(200_000));
    const s = await uploaded(c);
    // The finish recorded its temporary and moved the staging file there, then the server died.
    expect(store.setTempName(s, TEMP)).toBe(true);
    mkdirSync(join(projectDir, "sources"));
    renameSync(join(stagingDir, s, "data"), join(projectDir, "sources", TEMP));
    await forget(s);
    await finisher().restart();
    expect(await status(s)).toMatchObject({ state: "done", result: { contentHash: c.hash, location: { path: `sources/${placedName(c)}` } } });
    expect(sources()).toEqual([placedName(c)]);
    expect(existsSync(join(stagingDir, s))).toBe(false);
    expect(store.placed(PROJECT, `sources/${placedName(c)}`)?.contentHash).toBe(c.hash);
  });

  test("a restart with nothing of the upload left fails the session", async () => {
    const c = inMemory(media(5000));
    const s = await uploaded(c);
    expect(store.setTempName(s, TEMP)).toBe(true);
    await forget(s);
    await finisher().restart();
    expect(await status(s)).toMatchObject({ state: "failed", error: { code: "INGEST_NOT_FOUND" } });
    expect(existsSync(join(stagingDir, s))).toBe(false);
  });
});

describe("a closed project", () => {
  test("closed_project_finish_waits (a project outside the roots, until it opens again)", async () => {
    const c = inMemory(media(5000));
    const s = await uploaded(c);
    // Outside the project and library roots: reachable only while open (its folder is a root then).
    roots = [join(tmp, "elsewhere")];
    open.delete(PROJECT);
    const f = finisher();
    await f.placing(s);
    expect((await status(s)).state).toBe("placing");
    expect(existsSync(join(stagingDir, s, "data"))).toBe(true);
    f.opened("01otherproject000000000000");
    expect((await status(s)).state).toBe("placing");
    open.add(PROJECT);
    f.opened(PROJECT);
    await until(() => store.get(s)?.state === "done");
    expect(sources()).toEqual([placedName(c)]);
  });

  test("a store error on open or restart is logged, never thrown into the registry's open", async () => {
    const logs: string[] = [];
    const broken = { get: (id: string) => store.get(id), setTempName: (id: string, t: string) => store.setTempName(id, t), placed: (p: string, path: string) => store.placed(p, path), live: () => { throw new Error("database is locked"); } };
    const f = finisher({ store: broken, log: (m) => void logs.push(m) });
    expect(() => f.opened(PROJECT)).not.toThrow();
    await f.restart();
    expect(logs).toHaveLength(2);
  });

  test("restart_closed_project_inside_roots_finishes (nobody opens it)", async () => {
    const c = inMemory(media(200_000));
    const s = await uploaded(c);
    // After a restart no project is open; this one lies inside the device's roots.
    open.delete(PROJECT);
    await forget(s, Buffer.from(c.slice(0, c.size)));
    await finisher().restart();
    expect(await status(s)).toMatchObject({ state: "done", result: { contentHash: c.hash } });
    expect(sources()).toEqual([placedName(c)]);
  });
});

describe("a session that ends during its finish", () => {
  /** fin-node's finish, then `meanwhile` before the finisher sees the answer. */
  const racing = (meanwhile: () => Promise<unknown> | void) => finisher({ native: { ...NATIVE, finish: async (r) => {
    const placed = await ingestFinish(r);
    await meanwhile();
    return placed;
  } } });

  test("revoked_device_finish_fails (before the placement, and during it: the file taken back)", async () => {
    const c = inMemory(media(5000));
    const s = await uploaded(c);
    live.delete(DEV.id);
    await finisher().placing(s);
    expect(store.get(s)).toMatchObject({ state: "failed", error: { code: "CREDENTIAL_REVOKED" } });
    expect([sources(), existsSync(join(stagingDir, s))]).toEqual([[], false]);
    live.add(DEV.id);
    const t = await uploaded(inMemory(media(6000)));
    await racing(() => void live.delete(DEV.id)).placing(t);
    expect(store.get(t)).toMatchObject({ state: "failed", error: { code: "CREDENTIAL_REVOKED" } });
    expect(sources()).toEqual([]);
  });

  test("session_ended_during_finish_is_never_done (the file it created removed, a reused one kept)", async () => {
    const c = inMemory(media(5000));
    const s = await uploaded(c);
    await racing(() => api.end(s, "expired")).placing(s);
    expect(store.get(s)?.state).toBe("expired");
    expect(sources()).toEqual([]);
    expect(store.placed(PROJECT, `sources/${placedName(c)}`)).toBeUndefined();
    // The same bytes already under the content name, not this finish's: reused, and left.
    const t = await uploaded(c);
    writeFileSync(join(projectDir, "sources", placedName(c)), c.slice(0, c.size));
    await racing(() => api.end(t, "expired")).placing(t);
    expect(store.get(t)?.state).toBe("expired");
    expect(sources()).toEqual([placedName(c)]);
  });
});

describe("the probe of a placed file", () => {
  const assetDeps = (withIngest: boolean) => ({
    registry: { ensure: () => Effect.void, snapshot: () => Effect.die("unused") },
    projects: projects(),
    ...(withIngest ? { ingestHash: (projectId: string, path: string, fingerprint: string) => api.placedHash(projectId, path, fingerprint) } : {}),
  });

  test("probe_reuses_ingest_hash_above_256mib (no media.hash needed)", { timeout: 120_000 }, async () => {
    const c = silence(300 * MIB);
    const s = await uploaded(c, "take.wav");
    await finisher().placing(s);
    const path = join(projectDir, "sources", placedName(c, "take.wav"));
    expect((await status(s)).state).toBe("done");
    // The probe alone does not hash a file this large: the add would wait for a `media.hash` job.
    const plain = await Effect.runPromise(assetProbe(assetDeps(false) as never, LOCAL, PROJECT, path));
    expect([plain.kind, plain.size, plain.contentHash]).toEqual(["media", c.size, undefined]);
    // With the ingest's record, the probe answers the upload's hash: the add carries it.
    const probed = await Effect.runPromise(assetProbe(assetDeps(true) as never, LOCAL, PROJECT, path));
    expect([probed.kind, probed.fingerprint, probed.contentHash]).toEqual(["media", plain.fingerprint, c.hash]);
  });

  test("probe_rehashes_if_file_changed (mtime, size, or dev/ino moved: no reuse)", async () => {
    // Each case changes one stat field of the record and keeps the rest, the `fp2` passed being the
    // record's: the stat compare alone refuses it (a real probe of a grown file gets another `fp2` too).
    const f = finisher();
    const T = 1_900_000_000; // a whole second: `utimes` restores it exactly
    const statOf = (path: string) => {
      const st = statSync(path, { bigint: true });
      return { size: st.size, mtimeNs: st.mtimeNs, dev: st.dev, ino: st.ino };
    };
    const files = [];
    for (const name of ["a.wav", "b.wav", "c.wav"]) {
      const c = inMemory(wav(400_000));
      await f.placing(await uploaded(c, name));
      const path = join(projectDir, "sources", placedName(c, name));
      const row = store.placed(PROJECT, `sources/${placedName(c, name)}`)!;
      utimesSync(path, T, T);
      store.putPlaced({ ...row, mtimeNs: String(statOf(path).mtimeNs) });
      expect(await api.placedHash(PROJECT, path, row.fingerprint)).toBe(c.hash);
      files.push({ path, fp: row.fingerprint, before: statOf(path) });
    }
    const [touched, grown, copied] = files as [(typeof files)[0], (typeof files)[0], (typeof files)[0]];
    // The mtime only.
    utimesSync(touched.path, T + 1, T + 1);
    expect(statOf(touched.path)).toEqual({ ...touched.before, mtimeNs: BigInt(T + 1) * 1_000_000_000n });
    expect(await api.placedHash(PROJECT, touched.path, touched.fp)).toBeUndefined();
    // The size only: a byte appended in place, the mtime put back.
    appendFileSync(grown.path, Buffer.from([1]));
    utimesSync(grown.path, T, T);
    expect(statOf(grown.path)).toEqual({ ...grown.before, size: grown.before.size + 1n });
    expect(await api.placedHash(PROJECT, grown.path, grown.fp)).toBeUndefined();
    // The identity only: a copy of the same bytes, with the same mtime, put in its place.
    copyFileSync(copied.path, `${copied.path}.copy`);
    utimesSync(`${copied.path}.copy`, T, T);
    renameSync(`${copied.path}.copy`, copied.path);
    const now = statOf(copied.path);
    expect({ ...now, ino: copied.before.ino }).toEqual(copied.before);
    expect(now.ino).not.toBe(copied.before.ino);
    expect(await api.placedHash(PROJECT, copied.path, copied.fp)).toBeUndefined();
    // Another project, or a fingerprint no record holds: nothing.
    const [, , kept] = files;
    expect(await api.placedHash("01otherproject000000000000", kept!.path, kept!.fp)).toBeUndefined();
    expect(await api.placedHash(PROJECT, kept!.path, `fp2:${"0".repeat(64)}`)).toBeUndefined();
  });
});

describe("limits", () => {
  test("limits_one_source (fin-probe, fin and finisherd read limits.json; ingest takes the linked column)", async () => {
    // finisherd: no cap for a linked (or ingested) media file or image, 16 MiB for an SVG.
    expect([maxBytes("linked", "media"), maxBytes("linked", "image"), maxBytes("linked", "svg")]).toEqual([undefined, undefined, LIMITS.linkedMaxBytes.svg]);
    expect(probeLimit({ kind: "media", size: 3 * GIB }, "/x.wav", "linked")).toBeUndefined();
    // fin-probe's ingest check refuses an SVG over the same number.
    const svg = Buffer.concat([Buffer.from('<svg xmlns="http://www.w3.org/2000/svg">'), Buffer.alloc(LIMITS.linkedMaxBytes.svg! + 1 - 46, 0x20), Buffer.from("</svg>")]);
    const s = await uploaded(inMemory(svg), "big.svg");
    await finisher().placing(s);
    expect(await status(s)).toMatchObject({ state: "failed", error: { code: "ASSET_TOO_LARGE" } });
    expect(store.get(s)?.error?.details).toMatchObject({ size: svg.length, max: LIMITS.linkedMaxBytes.svg, kind: "svg" });
    // fin-probe and fin compile in the one table finisherd imports.
    const repo = join(import.meta.dirname, "..", "..", "..", "..");
    for (const file of ["crates/fin-probe/src/place.rs", "crates/fin/src/limits.rs"]) {
      expect(readFileSync(join(repo, file), "utf8"), file).toMatch(/include_str!\("[./]*packages\/contracts\/limits\.json"\)/);
    }
  });
});

describe("the library indexer", () => {
  test("library_under_root_sees_placed_file_not_temp", { timeout: 90_000 }, async () => {
    // The project folder inside a library root (a project's `sources/` is the one part a scan lists).
    const libRoot = join(liveRoots(), "raw");
    mkdirSync(libRoot);
    projectDir = join(libRoot, "Project");
    mkdirSync(projectDir);
    writeFileSync(join(projectDir, "finisher.project.json"), "{}");
    roots = [libRoot];
    const c = inMemory(media(5000));
    await finisher().placing(await uploaded(c));
    // A temporary a cut-off copy left beside it.
    writeFileSync(join(projectDir, "sources", TEMP), media(4000));
    const rig = await liveRig();
    const h = libraryHandlers({ service: rig.svc, engine: rig.t.engine, guard: <A>(_t: string, e: Effect.Effect<A, FinError>) => e }) as unknown as Record<string, (req: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
    const options = { client: { id: 1 }, headers: {}, guard: { denyBranches: [] }, principal: LOCAL };
    const call = <A>(tag: string, req: object) => Effect.runPromise(h[tag]!(req, options)) as Promise<A>;
    const added = await call<{ library: { id: string }; job?: { id: string } }>("library.add", { root: libRoot, name: "Raw" });
    expect((await rig.t.wait(added.job!.id, 30_000)).state).toBe("succeeded");
    await until(() => rig.svc.view(rig.svc.registry.get(added.library.id)!).lastScan !== undefined);
    const listing = await call<{ files: Array<{ display: string }> }>("library.files", { id: added.library.id, dir: "Project/sources" });
    expect(listing.files.map((f) => f.display)).toEqual([`Project/sources/${placedName(c)}`]);
  });
});
