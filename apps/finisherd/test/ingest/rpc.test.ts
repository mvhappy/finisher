// Remote ingest, Task 5 (plan 2026-11-28-remote-ingest): `ingest.begin|resume|status|list|cancel`
// over the session store, with ownership, the session-count caps and the free-disk headroom
// (Owner decision 3: no byte cap per file, device or server), the session's capability token and
// the audit rows. The clock, the volumes, the storage classifier and the on-disk fingerprint are
// fakes; the staging file and the placed-name rule are fin-node's own.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { auditDetailsValid, type FinError, INGEST_DEFAULTS, type IngestBeginRequest, type Principal, SCOPES } from "@finisher/contracts";
import { ingestDiscard, ingestOpen, ingestPlacedName } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { authorize } from "../../src/chain/authorize.ts";
import type { ChainProjects } from "../../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import type { AuditInput } from "../../src/control/audit.ts";
import { IngestApi, type IngestApiDeps, projectFolder } from "../../src/ingest/api.ts";
import { MAX_OPEN_PER_DEVICE, MAX_OPEN_PER_SERVER, type Volume } from "../../src/ingest/quota.ts";
import { IngestStore } from "../../src/ingest/store.ts";
import { IngestTokens } from "../../src/ingest/tokens.ts";
import { wireIngest } from "../../src/ingest/wiring.ts";
import { CONSOLE, LOCAL } from "../../src/principal.ts";
import { CAPABILITIES, RPC_TAGS } from "../../src/server-rpc.ts";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const GIB = 2 ** 30;

const device = (n: number): Principal => ({ kind: "device", id: `01device${String(n).padStart(18, "0")}`, scopes: [...SCOPES], projects: "*", branches: "*", human: true });
const DEV_A = device(1);
const DEV_B = device(2);
const PROJECT = "01project0000000000000000p";
const hash = (n: number): string => `blake3:${n.toString(16).padStart(64, "0")}`;

let tmp: string;
let projectDir: string;
let stagingDir: string;
let control: ControlStore;
let store: IngestStore;
let tokens: IngestTokens;
let now: number;
let audits: AuditInput[];
let live: Set<string>;
let volumes: Map<string, Volume>;
let storage: Map<string, string>;
let fingerprints: Map<string, string>;
let api: IngestApi;

/** The volume `path` is on: the staging root's or the project folder's, as the test sets them. */
const volumeAt = (path: string): Volume => {
  for (const [root, v] of volumes) if (path === root || path.startsWith(`${root}/`)) return v;
  throw new Error(`no fake volume for ${path}`);
};

function deps(over: Partial<IngestApiDeps> = {}): IngestApiDeps {
  return {
    control,
    store,
    tokens,
    stagingDir,
    settings: () => INGEST_DEFAULTS,
    now: () => now,
    volume: async (p) => volumeAt(p),
    storageOf: async (dir) => storage.get(dir) ?? "local",
    rootIdentity: async () => ({ dev: 7n, ino: 42n }),
    fingerprintAt: async (_root, path) => {
      const f = fingerprints.get(path);
      if (f === undefined) throw Object.assign(new Error("gone"), { code: "FILE_NOT_FOUND" });
      return f;
    },
    placedName: ingestPlacedName,
    staging: { open: ingestOpen, discard: ingestDiscard },
    deviceLive: (id) => live.has(id),
    audit: { append: (e) => void audits.push(e) },
    ...over,
  };
}

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "ingest-rpc-")));
  projectDir = join(tmp, "Project");
  mkdirSync(projectDir);
  const serverData = join(tmp, "sd");
  mkdirSync(serverData, { mode: 0o700 });
  stagingDir = join(serverData, "ingest");
  mkdirSync(stagingDir, { mode: 0o700 });
  now = 1_800_000_000_000;
  control = openControlStore(serverData, { serverId: "sid-1", checkpoint: false, clock: () => now });
  store = new IngestStore(control.db, () => now);
  tokens = new IngestTokens();
  audits = [];
  live = new Set(Array.from({ length: 16 }, (_, i) => device(i + 1).id));
  // Staging and project on two volumes, each with plenty of room, unless a test says otherwise.
  volumes = new Map([
    [stagingDir, { free: 4096 * GIB, total: 8192 * GIB, dev: "1" }],
    [projectDir, { free: 4096 * GIB, total: 8192 * GIB, dev: "2" }],
  ]);
  storage = new Map();
  fingerprints = new Map();
  api = new IngestApi(deps());
});

afterEach(async () => {
  await control.close();
  rmSync(tmp, { recursive: true, force: true });
});

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = async <A>(e: Effect.Effect<A, FinError>): Promise<FinError> => {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) throw new Error(`expected a failure, got ${JSON.stringify(exit.value)}`);
  return (Exit.findErrorOption(exit) as { value: FinError }).value;
};

const req = (over: Partial<IngestBeginRequest> = {}): IngestBeginRequest => ({ projectId: PROJECT, name: "clip.mp4", bytes: 10 << 20, contentHash: hash(1), ...over });
const begin = (p: Principal, over: Partial<IngestBeginRequest> = {}, dir = projectDir) => api.begin(p, req(over), { id: over.projectId ?? PROJECT, dir });
async function session(p: Principal, over: Partial<IngestBeginRequest> = {}) {
  const r = await run(begin(p, over));
  if (r.kind !== "session") throw new Error("expected a session");
  return r;
}

describe("ingest.begin", () => {
  test("begin_by_device_answers_token", async () => {
    const r = await session(DEV_A);
    expect(r).toMatchObject({ kind: "session", offset: 0, chunkBytes: INGEST_DEFAULTS.chunkBytes, expiresAt: now + 48 * HOUR, sessionExpiresAt: now + 30 * DAY });
    expect(r.session).toMatch(/^[0-9a-z]{26}$/);
    expect(r.token).toMatch(/^[A-Za-z0-9_-]{43}$/);
    expect(r.syncNotice).toBeUndefined();
    expect(existsSync(join(stagingDir, r.session, "data"))).toBe(true);
    expect(store.own(r.session, DEV_A.id)).toMatchObject({ state: "open", bytes: 10 << 20, name: "clip.mp4", rootIdentity: JSON.stringify({ dev: "7", ino: "42" }) });
    expect(api.check(r.token, r.session)?.id).toBe(r.session);
    expect(api.check(r.token, "01other000000000000000000x")).toBeUndefined();
    // The audit row: ids and the size, never the name or the token.
    expect(audits).toEqual([{ kind: "ingest.begin", principal: { kind: "device", id: DEV_A.id }, outcome: "ok", details: { sessionId: r.session, deviceId: DEV_A.id, projectId: PROJECT, bytes: 10 << 20 } }]);
    expect(auditDetailsValid("ingest.begin", audits[0]!.details)).toBe(true);
    expect(JSON.stringify(audits)).not.toContain(r.token);
  });

  test("begin_by_console_local_agent_refused", async () => {
    const agent: Principal = { kind: "agent", id: "01agent000000000000000000a", scopes: [...SCOPES], projects: "*", branches: "*", human: false };
    const projects = { isOpen: () => true } as unknown as ChainProjects;
    const resolved = { payload: {}, projects: [], paths: [], probePaths: [], facts: {} };
    for (const p of [{ ...CONSOLE, scopes: [...SCOPES] }, { ...LOCAL, scopes: [...SCOPES] }, agent]) {
      // The chain refuses first (Decision 5), and the handler again behind it.
      const chain = await Effect.runPromiseExit(authorize("ingest.begin", p, {}, resolved, projects));
      expect(Exit.isFailure(chain), p.kind).toBe(true);
      expect(await fail(begin(p)), p.kind).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "principalKind", principal: p.kind, allowed: ["device"] } });
    }
    expect(store.list(CONSOLE.id)).toEqual([]);
  });

  test("begin_outside_allowed_roots_refused", async () => {
    const roots = join(tmp, "roots");
    const inside = join(roots, "In");
    const outside = join(tmp, "Out");
    mkdirSync(inside, { recursive: true });
    mkdirSync(outside);
    // Open here, so the registry names their folders; the device's roots are only `roots` (the
    // fake leaves out the open folders `handler-ctx.ts` adds: the handler checks again).
    const dirs: Record<string, string> = { pIn: inside, pOut: outside };
    const ensured: string[] = [];
    const projects: ChainProjects & { ensure(id: string): Effect.Effect<void, FinError> } = {
      isOpen: (id) => id in dirs,
      dirOf: (id) => dirs[id],
      resolveBranch: () => Effect.succeed("main"),
      branches: () => Effect.succeed([]),
      allowedRoots: () => Effect.succeed([roots]),
      ensure: (id) => Effect.sync(() => void ensured.push(id)),
    };
    expect(await fail(projectFolder(DEV_A, "pOut", projects))).toMatchObject({ code: "PATH_NOT_ALLOWED" });
    expect(ensured).toEqual([]);
    expect(await run(projectFolder(DEV_A, "pIn", projects))).toBe(inside);
    expect(ensured).toEqual(["pIn"]);
    expect(await fail(projectFolder(DEV_A, "pNone", projects))).toMatchObject({ code: "PROJECT_NOT_FOUND" });
  });

  test("begin_same_hash_returns_same_session", async () => {
    const first = await session(DEV_A);
    now += HOUR;
    const again = await session(DEV_A);
    expect(again.session).toBe(first.session);
    // A begin resumes: a fresh token, the old one dies; still one reservation.
    expect(again.token).not.toBe(first.token);
    expect(api.check(first.token, first.session)).toBeUndefined();
    expect(api.check(again.token, first.session)?.id).toBe(first.session);
    expect(store.reserved(DEV_A.id).device.sessions).toBe(1);
    // Another device's begin of the same bytes is its own session.
    expect((await session(DEV_B)).session).not.toBe(first.session);
  });

  test("parallel_begins_same_hash_one_session", async () => {
    // Both begins pass their probes before either inserts: the second finds the first's session
    // inside the transaction (no second row against the unique index), with its own token.
    const [a, b] = await Promise.all([session(DEV_A), session(DEV_A)]);
    expect(b.session).toBe(a.session);
    expect(b.token).not.toBe(a.token);
    expect(store.list(DEV_A.id)).toHaveLength(1);
    expect(readdirSync(stagingDir)).toEqual([a.session]);
    expect(audits.filter((e) => e.kind === "ingest.begin")).toHaveLength(1);
  });

  test("begin_known_hash_answers_existing", async () => {
    const path = "sources/clip-0000000000000000.mp4";
    const fp = `fp2:${"c".repeat(64)}`;
    store.putPlaced({ projectId: PROJECT, path, contentHash: hash(1), fingerprint: fp, bytes: 10 << 20, mtimeNs: "1", dev: "2", ino: "3", displayName: "clip.mp4" });
    fingerprints.set(join(projectDir, path), fp);
    const r = await run(begin(DEV_A));
    expect(r).toEqual({ kind: "existing", placed: { location: { root: { kind: "project" }, path }, path: join(projectDir, path), fingerprint: fp, contentHash: hash(1) } });
    expect(store.list(DEV_A.id)).toEqual([]);
    // The file on disk no longer has those bytes: its row goes and a session is made.
    fingerprints.set(join(projectDir, path), `fp2:${"d".repeat(64)}`);
    expect((await run(begin(DEV_A))).kind).toBe("session");
    expect(store.placedByHash(PROJECT, hash(1))).toEqual([]);
  });

  // Owner decision 3 (limits: free-disk headroom only) replaces the plan's byte caps: the three
  // `begin_over_*_cap` rows become "no byte cap", and the caps that remain count sessions.
  test("begin_over_file_cap: a file is never refused for its size, only for the headroom", async () => {
    const huge = 3000 * GIB;
    const r = await session(DEV_A, { bytes: huge });
    expect(store.own(r.session, DEV_A.id)?.bytes).toBe(huge);
  });

  test("begin_over_device_cap: no byte cap per device; at most 8 open sessions each", async () => {
    for (let i = 0; i < MAX_OPEN_PER_DEVICE; i++) await session(DEV_A, { contentHash: hash(100 + i), bytes: 400 * GIB });
    expect(store.reserved(DEV_A.id).device.bytes).toBe(MAX_OPEN_PER_DEVICE * 400 * GIB);
    expect(await fail(begin(DEV_A, { contentHash: hash(999), bytes: 1 }))).toMatchObject({ code: "INGEST_TOO_MANY", details: { limit: 8 } });
    // Another device is not held back by this one's sessions.
    expect((await session(DEV_B, { contentHash: hash(999) })).kind).toBe("session");
  });

  test("begin_over_server_cap: no byte cap per server; at most 64 open sessions in all", async () => {
    expect(MAX_OPEN_PER_SERVER).toBe(64);
    for (let d = 1; d <= MAX_OPEN_PER_SERVER / MAX_OPEN_PER_DEVICE; d++) {
      for (let i = 0; i < MAX_OPEN_PER_DEVICE; i++) await session(device(d), { contentHash: hash(d * 100 + i), bytes: 50 * GIB });
    }
    expect(store.reserved(DEV_A.id).server).toEqual({ sessions: 64, bytes: 64 * 50 * GIB });
    expect(await fail(begin(device(9), { contentHash: hash(1), bytes: 1 }))).toMatchObject({ code: "INGEST_TOO_MANY", details: { limit: 64 } });
  });

  test("begin_disk_headroom (a half-written session counts only its unwritten bytes)", async () => {
    // A 100 GiB staging volume: the headroom is max(10 GiB, 5 %) = 10 GiB.
    volumes.set(stagingDir, { free: 50 * GIB, total: 100 * GIB, dev: "1" });
    const first = await session(DEV_A, { bytes: 30 * GIB, contentHash: hash(1) });
    // 50 − 30 unwritten = 20 free; 15 GiB more would leave 5 GiB, under the 10 GiB headroom.
    expect(await fail(begin(DEV_A, { bytes: 15 * GIB, contentHash: hash(2) }))).toMatchObject({
      code: "INGEST_QUOTA",
      details: { reason: "disk", limit: 10 * GIB, needed: 15 * GIB },
    });
    // Half of the first is written: those bytes already took their space (free drops with them).
    expect(store.advance(first.session, 0, INGEST_DEFAULTS.chunkBytes)).toBe(true);
    volumes.set(stagingDir, { free: 50 * GIB - INGEST_DEFAULTS.chunkBytes, total: 100 * GIB, dev: "1" });
    expect(await fail(begin(DEV_A, { bytes: 15 * GIB, contentHash: hash(2) }))).toMatchObject({ code: "INGEST_QUOTA" });
    for (let off = INGEST_DEFAULTS.chunkBytes; off < 15 * GIB; off += INGEST_DEFAULTS.chunkBytes) expect(store.advance(first.session, off, off + INGEST_DEFAULTS.chunkBytes)).toBe(true);
    volumes.set(stagingDir, { free: 35 * GIB, total: 100 * GIB, dev: "1" });
    // 35 free − 15 unwritten − 10 new = 10: exactly the headroom.
    expect((await session(DEV_A, { bytes: 10 * GIB, contentHash: hash(2) })).kind).toBe("session");
    // The percentage wins on a big volume: 5 % of 1 TiB is 51.2 GiB.
    volumes.set(stagingDir, { free: 100 * GIB, total: 1024 * GIB, dev: "1" });
    // 100 free − 25 unwritten − 51.2 reserve leaves 23.8 GiB: not 30.
    expect(await fail(begin(DEV_A, { bytes: 30 * GIB, contentHash: hash(3) }))).toMatchObject({ code: "INGEST_QUOTA", details: { reason: "disk" } });
    expect((await session(DEV_A, { bytes: 20 * GIB, contentHash: hash(3) })).kind).toBe("session");
  });

  test("begin_same_volume_counts_once", async () => {
    // Staging and the project on one volume: the file is moved there, so it is counted once.
    volumes.set(stagingDir, { free: 30 * GIB, total: 100 * GIB, dev: "1" });
    volumes.set(projectDir, { free: 30 * GIB, total: 100 * GIB, dev: "1" });
    expect((await session(DEV_A, { bytes: 20 * GIB })).kind).toBe("session");
    // On two volumes the destination must take it too, with its own headroom.
    volumes.set(stagingDir, { free: 100 * GIB, total: 100 * GIB, dev: "1" });
    volumes.set(projectDir, { free: 25 * GIB, total: 100 * GIB, dev: "2" });
    expect(await fail(begin(DEV_A, { bytes: 20 * GIB, contentHash: hash(2) }))).toMatchObject({ code: "INGEST_QUOTA", details: { reason: "disk", limit: 15 * GIB, needed: 20 * GIB } });
  });

  test("begin_sync_folder_answers_sync_notice", async () => {
    storage.set(projectDir, "sync:icloud");
    const r = await session(DEV_A);
    expect(r.syncNotice).toEqual({ kind: "syncUpload", provider: "icloud", bytes: 10 << 20 });
    storage.set(projectDir, "local");
    expect((await session(DEV_A, { contentHash: hash(2) })).syncNotice).toBeUndefined();
    storage.set(projectDir, "network");
    expect((await session(DEV_A, { contentHash: hash(3) })).syncNotice).toBeUndefined();
  });

  test("begin_by_unpaired_or_revoked_device_refused", async () => {
    live.delete(DEV_A.id);
    expect(await fail(begin(DEV_A))).toMatchObject({ code: "CREDENTIAL_REVOKED" });
    expect(await fail(begin(device(77)))).toMatchObject({ code: "CREDENTIAL_REVOKED" });
    expect(store.live()).toEqual([]);
  });

  test("begin_name_nfc_normalised", async () => {
    const r = await session(DEV_A, { name: "Café clip.mov" });
    expect(store.own(r.session, DEV_A.id)?.name).toBe("Café clip.mov");
    const list = await run(api.list(DEV_A));
    expect(list.sessions[0]?.name).toBe("Café clip.mov");
  });

  test("begin_name_too_long_after_nfc_refused", async () => {
    // 85 × U+0958 is 255 bytes as sent; NFC decomposes each (a composition exclusion) to 6 bytes:
    // past one component's 255, so the name cannot be placed and no session is made.
    expect(await fail(begin(DEV_A, { name: "क़".repeat(85) }))).toMatchObject({ code: "INGEST_PLACE_REFUSED", details: { reason: "name" } });
    expect(store.live()).toEqual([]);
    // Names that sanitise to `_`s place.
    expect((await session(DEV_A, { name: "відео.mp4" })).kind).toBe("session");
  });

  test("ninth_open_session_refused (an ended one frees its slot)", async () => {
    const made = [];
    for (let i = 0; i < 8; i++) made.push(await session(DEV_A, { contentHash: hash(10 + i) }));
    expect(await fail(begin(DEV_A, { contentHash: hash(50) }))).toMatchObject({ code: "INGEST_TOO_MANY", details: { limit: 8 } });
    // The same bytes again resume their own session: no new slot is taken.
    expect((await session(DEV_A, { contentHash: hash(10) })).session).toBe(made[0]!.session);
    await run(api.cancel(DEV_A, made[3]!.session));
    expect((await session(DEV_A, { contentHash: hash(50) })).kind).toBe("session");
  });

  test("parallel_begins_race_one_wins (two begins for the last free bytes)", async () => {
    volumes.set(stagingDir, { free: 25 * GIB, total: 100 * GIB, dev: "1" });
    const [a, b] = await Promise.all([Effect.runPromiseExit(begin(DEV_A, { bytes: 10 * GIB, contentHash: hash(1) })), Effect.runPromiseExit(begin(DEV_B, { bytes: 10 * GIB, contentHash: hash(2) }))]);
    expect([a, b].filter(Exit.isSuccess)).toHaveLength(1);
    const lost = [a, b].find(Exit.isFailure)!;
    expect((Exit.findErrorOption(lost) as { value: FinError }).value).toMatchObject({ code: "INGEST_QUOTA", details: { reason: "disk" } });
    const [winner] = store.live();
    expect(store.live()).toHaveLength(1);
    // The loser left no staging behind.
    expect(readdirSync(stagingDir)).toEqual([winner!.id]);
  });
});

describe("ownership: another device's session is INGEST_NOT_FOUND", () => {
  test("status_of_other_device_not_found", async () => {
    const r = await session(DEV_A);
    const other = await fail(api.status(DEV_B, r.session));
    const unknown = await fail(api.status(DEV_B, "01nosuchsession00000000000"));
    expect(other).toMatchObject({ code: "INGEST_NOT_FOUND", details: { session: r.session } });
    // Byte for byte the answer an unknown id gets, but for the id itself.
    expect(JSON.stringify(other).replaceAll(r.session, "X")).toBe(JSON.stringify(unknown).replaceAll("01nosuchsession00000000000", "X"));
    expect(await fail(api.resume(DEV_B, r.session))).toMatchObject({ code: "INGEST_NOT_FOUND" });
    expect(await run(api.status(DEV_A, r.session))).toEqual({ state: "open", offset: 0, bytes: 10 << 20 });
  });

  test("cancel_of_other_device_not_found", async () => {
    const r = await session(DEV_A);
    expect(await fail(api.cancel(DEV_B, r.session))).toMatchObject({ code: "INGEST_NOT_FOUND", details: { session: r.session } });
    expect(store.own(r.session, DEV_A.id)?.state).toBe("open");
    expect(existsSync(join(stagingDir, r.session))).toBe(true);
    expect(api.check(r.token, r.session)?.id).toBe(r.session);
  });

  test("cancel_frees_reservation_and_staging", async () => {
    const r = await session(DEV_A);
    expect(store.reserved(DEV_A.id).device).toEqual({ sessions: 1, bytes: 10 << 20 });
    expect(await run(api.cancel(DEV_A, r.session))).toEqual({ session: r.session, cancelled: true });
    expect(store.reserved(DEV_A.id).device).toEqual({ sessions: 0, bytes: 0 });
    expect(existsSync(join(stagingDir, r.session))).toBe(false);
    expect(api.check(r.token, r.session)).toBeUndefined();
    expect(await run(api.status(DEV_A, r.session))).toEqual({ state: "failed", offset: 0, bytes: 10 << 20, error: { code: "CANCELLED", message: "the upload was cancelled" } });
    // A second cancel changes nothing.
    expect(await run(api.cancel(DEV_A, r.session))).toEqual({ session: r.session, cancelled: false });
    expect(audits.map((a) => a.kind)).toEqual(["ingest.begin", "ingest.cancel"]);
    for (const a of audits) expect(auditDetailsValid(a.kind, a.details), a.kind).toBe(true);
  });
});

describe("the session's token", () => {
  test("resume_renews_token_old_one_dies", async () => {
    const r = await session(DEV_A);
    expect(store.advance(r.session, 0, 1 << 20)).toBe(true);
    now += 2 * HOUR;
    const resumed = await run(api.resume(DEV_A, r.session));
    expect(resumed).toMatchObject({ session: r.session, offset: 1 << 20, chunkBytes: INGEST_DEFAULTS.chunkBytes, sessionExpiresAt: r.sessionExpiresAt });
    expect(resumed.expiresAt).toBe(r.expiresAt);
    expect(resumed.token).not.toBe(r.token);
    expect(api.check(r.token, r.session)).toBeUndefined();
    expect(api.check(resumed.token, r.session)?.id).toBe(r.session);
  });

  test("token_outlives_hours_between_chunks (30 hours idle: still accepted)", async () => {
    const r = await session(DEV_A);
    now += 30 * HOUR;
    expect(api.check(r.token, r.session)?.id).toBe(r.session);
    store.advance(r.session, 0, 1 << 20);
    now += 30 * HOUR;
    expect(api.check(r.token, r.session)?.id).toBe(r.session);
  });

  test("token_dies_with_session (done, failed, cancel, expired)", async () => {
    const done = await session(DEV_A, { contentHash: hash(1), bytes: 1 << 20 });
    const failed = await session(DEV_A, { contentHash: hash(2) });
    const cancelled = await session(DEV_A, { contentHash: hash(3) });
    const expired = await session(DEV_A, { contentHash: hash(4) });
    store.advance(done.session, 0, 1 << 20);
    store.toPlacing(done.session);
    const result = { location: { root: { kind: "project" as const }, path: "sources/clip-0000000000000001.mp4" }, path: join(projectDir, "sources", "clip-0000000000000001.mp4"), fingerprint: `fp2:${"e".repeat(64)}`, contentHash: hash(1), bytes: 1 << 20, displayName: "clip.mp4" };
    expect(await api.end(done.session, "done", { result })).toBe(true);
    expect(await api.end(failed.session, "failed", { error: { code: "INGEST_HASH_MISMATCH", message: "the bytes did not hash to the declared hash" } })).toBe(true);
    await run(api.cancel(DEV_A, cancelled.session));
    expect(await api.end(expired.session, "expired")).toBe(true);
    for (const s of [done, failed, cancelled, expired]) expect(api.check(s.token, s.session), s.session).toBeUndefined();
    // The ended sessions' staging is gone (`done`'s went with its placement).
    for (const s of [failed, cancelled, expired]) expect(existsSync(join(stagingDir, s.session)), s.session).toBe(false);
    expect(await run(api.status(DEV_A, done.session))).toEqual({ state: "done", offset: 1 << 20, bytes: 1 << 20, result });
    expect(await run(api.status(DEV_A, expired.session))).toMatchObject({ state: "failed", error: { code: "INGEST_EXPIRED" } });
    expect(await fail(api.resume(DEV_A, expired.session))).toMatchObject({ code: "INGEST_EXPIRED" });
    expect(await fail(api.resume(DEV_A, done.session))).toMatchObject({ code: "INGEST_NOT_FOUND" });
    const kinds = audits.map((a) => a.kind);
    expect(kinds.filter((k) => k !== "ingest.begin")).toEqual(["ingest.done", "ingest.failed", "ingest.cancel", "ingest.expired"]);
    for (const a of audits) expect(auditDetailsValid(a.kind, a.details), a.kind).toBe(true);
    expect(audits.find((a) => a.kind === "ingest.failed")).toMatchObject({ outcome: "failed", code: "INGEST_HASH_MISMATCH" });
  });

  test("a revoked device's tokens drop through Tickets.onDrop", async () => {
    const hooks: Array<(pred: (p: Principal) => boolean) => void> = [];
    const { volume, storageOf, rootIdentity, fingerprintAt } = deps();
    // Scoped: the sweeper's timer ends with the scope (the sessions stay usable).
    const wired = await Effect.runPromise(Effect.scoped(
      wireIngest({ serverData: join(tmp, "sd"), control, audit: { append: () => undefined }, tickets: { onDrop: (h) => void hooks.push(h) }, devices: { get: (id) => (live.has(id) ? { id } : undefined) }, clock: () => now }, { volume, storageOf, rootIdentity, fingerprintAt }),
    ));
    expect(hooks).toHaveLength(1);
    const a = await run(wired.api.begin(DEV_A, req(), { id: PROJECT, dir: projectDir }));
    const b = await run(wired.api.begin(DEV_B, req(), { id: PROJECT, dir: projectDir }));
    if (a.kind !== "session" || b.kind !== "session") throw new Error("expected sessions");
    hooks[0]!((p) => p.kind === "device" && p.id === DEV_A.id);
    expect(wired.api.check(a.token, a.session)).toBeUndefined();
    expect(wired.api.check(b.token, b.session)?.id).toBe(b.session);
    // Its sessions stay for the revoke path to end (Task 8); a resume over a live connection mints again.
    expect(store.own(a.session, DEV_A.id)?.state).toBe("open");
  });
});

describe("ingest.list and capabilities", () => {
  test("list_only_own", async () => {
    const a1 = await session(DEV_A, { contentHash: hash(1) });
    now += 1; // ids made in one millisecond are not ordered among themselves
    const a2 = await session(DEV_A, { contentHash: hash(2), projectId: "01project0000000000000000q" });
    await session(DEV_B, { contentHash: hash(3) });
    const all = await run(api.list(DEV_A));
    expect(all.sessions.map((s) => s.session)).toEqual([a1.session, a2.session]);
    expect(all.sessions[0]).toEqual({ session: a1.session, projectId: PROJECT, name: "clip.mp4", state: "open", offset: 0, bytes: 10 << 20, contentHash: hash(1), createdAt: now - 1, expiresAt: now - 1 + 48 * HOUR, sessionExpiresAt: now - 1 + 30 * DAY });
    expect((await run(api.list(DEV_A, PROJECT))).sessions.map((s) => s.session)).toEqual([a1.session]);
    expect((await run(api.list(DEV_B))).sessions).toHaveLength(1);
  });

  test("capabilities_list_ingest_rpcs (server.hello advertises them once abandoned sessions expire, Task 8)", () => {
    for (const tag of ["ingest.begin", "ingest.resume", "ingest.status", "ingest.list", "ingest.cancel"]) {
      expect(RPC_TAGS, tag).toContain(tag);
      expect(CAPABILITIES, tag).toContain(tag);
    }
  });
});
