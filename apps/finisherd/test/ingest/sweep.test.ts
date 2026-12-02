// Remote ingest, Task 8 (plan 2026-11-28-remote-ingest): the lifecycle of upload sessions
// (`ingest/sweep.ts`). The sweeper expires idle and old sessions (their staging deleted, their
// reservation freed, audited), prunes ended rows after 7 days and fails a session whose project
// the server no longer knows; the start sweep also deletes staging without a row, fails rows
// whose staging is gone and removes stale temporaries from `sources/`; a revoked device's
// sessions end synchronously inside `revokeDevice`. The sessions are `IngestApi`'s over a real
// control store and staging root; the clock and the volumes are fakes; the files are fin-node's.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { INGEST_DEFAULTS, type Principal, SCOPES } from "@finisher/contracts";
import { ingestDiscard, ingestFinish, ingestFinishFromTemp, ingestOpen, ingestPlacedName, ingestRemovePlaced, ingestResume, ingestSweepTemps, ingestWrite } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { revokeDevice } from "../../src/auth/revoke.ts";
import type { Audit, AuditInput } from "../../src/control/audit.ts";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import { IngestApi } from "../../src/ingest/api.ts";
import { pathNotAllowed } from "../../src/chain/fixes.ts";
import { IngestFinisher } from "../../src/ingest/finish.ts";
import { IngestFlights } from "../../src/ingest/http.ts";
import { IngestStore } from "../../src/ingest/store.ts";
import { IngestSweeper, KEEP_ENDED_MS } from "../../src/ingest/sweep.ts";
import { IngestTokens } from "../../src/ingest/tokens.ts";
import { type Content, GIB, inMemory, MIB, media } from "../support/ingest-content.ts";
import { until } from "../support/jobs.ts";

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
const PROJECT = "01project0000000000000000p";
const device = (n: number): Principal => ({ kind: "device", id: `01device${String(n).padStart(18, "0")}`, scopes: [...SCOPES], projects: "*", branches: "*", human: true });
const DEV_A = device(1);
const DEV_B = device(2);
/** An mtime long past: a temporary this old is stale whatever the clock (fin-node's 10 minutes). */
const LONG_AGO = new Date("2020-01-01T00:00:00Z");
const TEMP = (n: number) => `.~fin-01JDZ8X9Q0000000000000000${n}.tmp`;

let tmp: string;
let projectDir: string;
let stagingDir: string;
let control: ControlStore;
let store: IngestStore;
let api: IngestApi;
let tokens: IngestTokens;
let flights: IngestFlights;
let audits: AuditInput[];
let live: Set<string>;
let known: Set<string>;
let now: number;
/** Holds `ingestOpen` until it resolves (a begin caught between its row and its staging). */
let openGate: Promise<void> | undefined;
let logs: string[];

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "ingest-sweep-")));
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
  flights = new IngestFlights();
  audits = [];
  live = new Set([DEV_A.id, DEV_B.id]);
  known = new Set([PROJECT]);
  openGate = undefined;
  logs = [];
  api = new IngestApi({
    control,
    store,
    tokens,
    stagingDir,
    settings: () => ({ ...INGEST_DEFAULTS, chunkBytes: MIB }),
    now: () => now,
    volume: async () => ({ free: 4096 * GIB, total: 8192 * GIB, dev: "1" }),
    storageOf: async () => "local",
    rootIdentity: async (dir) => {
      const s = statSync(dir, { bigint: true });
      return { dev: s.dev, ino: s.ino };
    },
    fingerprintAt: async () => {
      throw Object.assign(new Error("gone"), { code: "FILE_NOT_FOUND" });
    },
    placedName: ingestPlacedName,
    staging: { open: async (...a) => (await openGate, ingestOpen(...a)), discard: ingestDiscard, resume: ingestResume },
    deviceLive: (id) => live.has(id),
    audit: { append: (e) => void audits.push(e) },
  });
});

afterEach(async () => {
  await control.close();
  rmSync(tmp, { recursive: true, force: true });
});

/** The project folders the sweeper finds, by id (`PROJECT`'s is `projectDir`). */
const folders = new Map<string, string>();

function sweeper(over: Partial<ConstructorParameters<typeof IngestSweeper>[0]> = {}): IngestSweeper {
  return new IngestSweeper({
    api,
    store,
    stagingDir,
    settings: () => INGEST_DEFAULTS,
    now: () => now,
    flights,
    projectKnown: (id) => known.has(id),
    projectFolder: async (id) => (known.has(id) ? (folders.get(id) ?? projectDir) : undefined),
    native: { discard: ingestDiscard, sweepTemps: ingestSweepTemps },
    log: (m) => void logs.push(m),
    ...over,
  });
}

/** Begins a session of `c` for `p`; `chunks` of it written. */
async function begun(p: Principal, c: Content, chunks = 0, projectId = PROJECT) {
  const r = await Effect.runPromise(api.begin(p, { projectId, name: "clip.mp4", bytes: c.size, contentHash: c.hash }, { id: projectId, dir: folders.get(projectId) ?? projectDir }));
  if (r.kind !== "session") throw new Error("expected a session");
  for (let i = 0, off = 0; i < chunks; i++, off += MIB) await write(r.session, c, off, Math.min(MIB, c.size - off));
  return r;
}

/** Writes one chunk of `c` through fin-node and records it. */
async function write(session: string, c: Content, off: number, len: number): Promise<void> {
  const w = await ingestWrite(session, off, len, c.chunkHash(off, len));
  await w.push(c.slice(off, len));
  api.chunkWritten(session, off, await w.end());
}

const NATIVE = { finish: ingestFinish, fromTemp: ingestFinishFromTemp, resume: ingestResume, discard: ingestDiscard, removePlaced: ingestRemovePlaced };

/** A finisher over the rig, its project open and reached, unless `over` says otherwise. */
function finisherOver(over: Partial<ConstructorParameters<typeof IngestFinisher>[0]> = {}): IngestFinisher {
  return new IngestFinisher({
    api,
    store,
    stagingDir,
    settings: () => INGEST_DEFAULTS,
    volume: async () => ({ free: 4096 * GIB, total: 8192 * GIB, dev: "1" }),
    reach: () => Effect.succeed(projectDir),
    projectOpen: () => true,
    deviceLive: (id) => live.has(id),
    native: NATIVE,
    ...over,
  });
}

const state = (s: string) => store.get(s)?.state;
const staged = (s: string) => existsSync(join(stagingDir, s));

describe("expiry and pruning", () => {
  test("idle_session_expires_and_frees_reservation (fake clock)", async () => {
    const s = await begun(DEV_A, inMemory(media(3 * MIB)), 1);
    now += 48 * HOUR - 1;
    await sweeper().sweep();
    expect(state(s.session)).toBe("open");
    now += 2;
    await sweeper().sweep();
    expect(state(s.session)).toBe("expired");
    expect(staged(s.session)).toBe(false);
    expect(store.reserved(DEV_A.id).device).toEqual({ sessions: 0, bytes: 0 });
    expect(api.check(s.token, s.session)).toBeUndefined();
    expect(audits.at(-1)).toMatchObject({ kind: "ingest.expired", outcome: "failed", code: "INGEST_EXPIRED" });
  });

  test("absolute_age_expires_active_session (30 days, chunks still arriving)", async () => {
    const c = inMemory(media(40 * MIB));
    const s = await begun(DEV_A, c);
    for (let day = 0; day < 30; day++) {
      await write(s.session, c, day * MIB, MIB);
      await sweeper().sweep();
      expect(state(s.session), `day ${day}`).toBe("open");
      now += DAY;
    }
    await write(s.session, c, 30 * MIB, MIB);
    await sweeper().sweep();
    expect(state(s.session)).toBe("expired");
    expect(staged(s.session)).toBe(false);
  });

  test("done_rows_pruned_after_7_days (ended rows kept for status, then deleted)", async () => {
    const old = await begun(DEV_A, inMemory(media(5000)));
    await api.end(old.session, "cancelled");
    now += DAY;
    const recent = await begun(DEV_A, inMemory(media(6000)));
    await api.end(recent.session, "failed", { error: { code: "INGEST_HASH_MISMATCH", message: "x" } });
    now += KEEP_ENDED_MS - DAY + 1;
    expect(KEEP_ENDED_MS).toBe(7 * DAY);
    await sweeper().sweep();
    expect(store.get(old.session)).toBeUndefined();
    expect(state(recent.session)).toBe("failed");
  });

  test("unknown_project_session_failed (INGEST_NOT_FOUND by the sweeper)", async () => {
    const s = await begun(DEV_A, inMemory(media(5000)));
    known.delete(PROJECT);
    await sweeper().sweep();
    expect(store.get(s.session)).toMatchObject({ state: "failed", error: { code: "INGEST_NOT_FOUND" } });
    expect(staged(s.session)).toBe(false);
  });

  test("closed_project_still_expires (a finish waiting on a closed project out of reach expires)", async () => {
    const c = inMemory(media(5000));
    const s = await begun(DEV_A, c, 1);
    expect(state(s.session)).toBe("placing");
    // Closed and outside the device's roots: the finish waits (owner question 8).
    const f = finisherOver({ reach: () => Effect.fail(pathNotAllowed("ingest.finish", projectDir)), projectOpen: () => false });
    await f.placing(s.session);
    expect(state(s.session)).toBe("placing");
    now += 48 * HOUR + 1;
    await sweeper().sweep();
    expect(state(s.session)).toBe("expired");
    expect(staged(s.session)).toBe(false);
    // Reopened later: nothing is placed.
    f.opened(PROJECT);
    expect(readdirSync(projectDir)).toEqual([]);
  });

  test("a finish that fails after its session ended removes the staging (the finisher's discardEnded)", async () => {
    const c = inMemory(media(5000));
    // A declared hash the bytes do not have: the finish fails and keeps the staging for a discard.
    const r = await Effect.runPromise(api.begin(DEV_A, { projectId: PROJECT, name: "clip.mp4", bytes: c.size, contentHash: inMemory(media(5000)).hash }, { id: PROJECT, dir: projectDir }));
    if (r.kind !== "session") throw new Error("expected a session");
    await write(r.session, c, 0, c.size);
    const discarded: string[] = [];
    const f = finisherOver({
      api: { end: api.end.bind(api), discardEnded: async (id: string) => (discarded.push(id), api.discardEnded(id)) },
      // The session expires while fin-node holds it (its staging cannot go then), then the finish fails.
      native: { ...NATIVE, finish: (req) => (store.end(r.session, "expired"), ingestFinish(req)) },
    });
    await f.placing(r.session);
    expect(state(r.session)).toBe("expired");
    expect(discarded).toEqual([r.session]);
    expect(staged(r.session)).toBe(false);
  });

  test("abandoned_session_cannot_be_written_after_expiry (its token 404s)", async () => {
    const c = inMemory(media(3 * MIB));
    const s = await begun(DEV_A, c, 1);
    now += 49 * HOUR;
    await sweeper().sweep();
    expect(api.check(s.token, s.session)).toBeUndefined();
    await expect(ingestWrite(s.session, MIB, MIB, c.chunkHash(MIB, MIB))).rejects.toMatchObject({ code: "INGEST_NOT_FOUND" });
    expect(api.chunkWritten(s.session, MIB, 2 * MIB)).toBeUndefined();
  });
});

/** The revoke path's dependencies, with this rig's sessions in it. */
function revokeDeps(sw: IngestSweeper) {
  return {
    tickets: { dropWhere: () => 0 },
    connections: { closeWhere: () => 0, revoke: () => undefined },
    audit: { append: () => undefined } as unknown as Audit,
    devices: { get: (id: string) => (live.has(id) ? { name: id } : undefined), markEnded: (id: string) => live.delete(id), persist: () => undefined },
    ingest: { endDevice: (id: string) => sw.revoke(id) },
  };
}

describe("revocation", () => {
  test("a failing ingest end never stops the revoke (tickets, connections, persist, audit still run)", () => {
    const calls: string[] = [];
    const appended: string[] = [];
    revokeDevice(
      {
        tickets: { dropWhere: () => (calls.push("tickets"), 0) },
        connections: { closeWhere: () => (calls.push("connections"), 0), revoke: () => void calls.push("revoke") },
        audit: { append: (e: AuditInput) => void appended.push(e.kind) } as unknown as Audit,
        devices: { get: () => ({ name: "phone" }), markEnded: () => true, persist: () => void calls.push("persist") },
        ingest: {
          endDevice: () => {
            throw Object.assign(new Error("database is locked"), { code: "SQLITE_BUSY" });
          },
        },
      },
      DEV_A.id,
      { reason: "owner", by: { kind: "console", id: "c" } },
    );
    expect(calls).toEqual(["revoke", "tickets", "connections", "persist"]);
    expect(appended).toEqual(["device.revoke"]);
  });

  test("revoke_ends_sessions_synchronously (rows ended and tokens dropped before revokeDevice returns)", async () => {
    const a1 = await begun(DEV_A, inMemory(media(5000)));
    const a2 = await begun(DEV_A, inMemory(media(6000)));
    const b = await begun(DEV_B, inMemory(media(7000)));
    const cut: string[] = [];
    const sw = sweeper();
    flights.cut = (s: string) => (cut.push(s), false);
    revokeDevice(revokeDeps(sw), DEV_A.id, { reason: "owner", by: { kind: "console", id: "c" } });
    // Synchronously: ended, tokens dead, requests cut.
    expect([state(a1.session), state(a2.session), state(b.session)]).toEqual(["failed", "failed", "open"]);
    expect(store.get(a1.session)?.error?.code).toBe("DEVICE_REVOKED");
    expect([api.check(a1.token, a1.session), api.check(a2.token, a2.session)]).toEqual([undefined, undefined]);
    expect(cut.sort()).toEqual([a1.session, a2.session].sort());
    // The staging goes after.
    await until(() => !staged(a1.session) && !staged(a2.session));
    expect(staged(b.session)).toBe(true);
    expect(audits.filter((a) => a.kind === "ingest.failed").map((a) => a.code)).toEqual(["DEVICE_REVOKED", "DEVICE_REVOKED"]);
  });

  test("revoke_during_write_never_advances (staging deleted after the write settles)", async () => {
    const c = inMemory(media(3 * MIB));
    const s = await begun(DEV_A, c);
    const w = await ingestWrite(s.session, 0, MIB, c.chunkHash(0, MIB));
    await w.push(c.slice(0, MIB));
    revokeDevice(revokeDeps(sweeper()), DEV_A.id, { reason: "self", by: { kind: "device", id: DEV_A.id } });
    expect(state(s.session)).toBe("failed");
    // The write the revoke raced settles: fin-node took it, the row does not move.
    const to = await w.end();
    expect(api.chunkWritten(s.session, 0, to)).toBeUndefined();
    expect(store.get(s.session)).toMatchObject({ state: "failed", offset: 0 });
    // Once nothing holds it (the chunk route's `finally`), the staging goes.
    await api.discardEnded(s.session);
    expect(staged(s.session)).toBe(false);
  });

  test("env_reset_ends_all_sessions and rotation_ends_all_sessions (the one revoke path, per device)", async () => {
    const sw = sweeper();
    for (const reason of ["reset", "rotation"] as const) {
      live = new Set([DEV_A.id, DEV_B.id]);
      const a = await begun(DEV_A, inMemory(media(5000)));
      const b = await begun(DEV_B, inMemory(media(6000)));
      // `env/descriptor.ts` ends every device through the same closure.
      for (const id of [DEV_A.id, DEV_B.id]) revokeDevice(revokeDeps(sw), id, { reason, by: { kind: "system", id: "finisherd" }, audit: false });
      expect([state(a.session), state(b.session)], reason).toEqual(["failed", "failed"]);
      expect(store.live()).toEqual([]);
      await until(() => !staged(a.session) && !staged(b.session));
    }
  });
});

describe("the start sweep", () => {
  test("a begin caught between its row and its staging is not failed", async () => {
    let release!: () => void;
    openGate = new Promise((r) => (release = r));
    const begin = begun(DEV_A, inMemory(media(5000)));
    await until(() => store.live().length === 1);
    await sweeper().start();
    expect(store.live()[0]?.state).toBe("open");
    release();
    const s = await begin;
    expect([state(s.session), staged(s.session)]).toEqual(["open", true]);
  });

  test("a temporary recorded while the sweep scans other projects is kept", async () => {
    const q = "01project0000000000000000q";
    const qDir = join(tmp, "ProjectQ");
    mkdirSync(join(qDir, "sources"), { recursive: true });
    folders.set(q, qDir);
    known.add(q);
    await begun(DEV_A, inMemory(media(5000)));
    const c = inMemory(media(6000));
    const p = await begun(DEV_B, c, 1, q);
    expect(state(p.session)).toBe("placing");
    // While the sweep is on `PROJECT`, `q`'s finish records its temporary and moves an old file there.
    const sw = sweeper({
      native: {
        discard: ingestDiscard,
        sweepTemps: async (dir, id, keep) => {
          if (dir === projectDir) {
            store.setTempName(p.session, TEMP(4));
            writeFileSync(join(qDir, "sources", TEMP(4)), c.slice(0, c.size));
            utimesSync(join(qDir, "sources", TEMP(4)), LONG_AGO, LONG_AGO);
          }
          return ingestSweepTemps(dir, id, keep);
        },
      },
    });
    await sw.sweep();
    expect(readdirSync(join(qDir, "sources"))).toEqual([TEMP(4)]);
    folders.delete(q);
  });

  test("a project's bad record or moved folder never stops the sweep, and a moved folder is logged once", async () => {
    const s = await begun(DEV_A, inMemory(media(5000)));
    // A replaced project folder: same path, another folder. The old one is moved aside, not
    // deleted: a deleted folder's inode can be reused at once (Linux, the land runner), and the
    // new folder would then carry the recorded identity.
    renameSync(projectDir, `${projectDir}.replaced`);
    mkdirSync(join(projectDir, "sources"), { recursive: true });
    writeFileSync(join(projectDir, "sources", TEMP(5)), "x");
    utimesSync(join(projectDir, "sources", TEMP(5)), LONG_AGO, LONG_AGO);
    // A second project whose recorded identity is not JSON.
    const q = "01project0000000000000000q";
    known.add(q);
    store.insert({ id: "01badrow00000000000000000a", device: DEV_B.id, projectId: q, name: "x.mp4", bytes: 1, contentHash: `blake3:${"7".repeat(64)}`, chunkBytes: MIB, rootIdentity: "garbage" });
    const sw = sweeper();
    await sw.sweep();
    await sw.sweep();
    expect(state(s.session)).toBe("open");
    // Nothing removed from the replaced folder (its identity is not the recorded one).
    expect(readdirSync(join(projectDir, "sources"))).toEqual([TEMP(5)]);
    expect(logs.filter((m) => m.includes("INGEST_PLACE_REFUSED"))).toHaveLength(1);
    expect(logs.some((m) => m.includes("temporaries"))).toBe(true);
  });

  test("start_sweep_orphan_staging (a staging folder without a live row goes)", async () => {
    const orphan = "01orphan00000000000000000a";
    mkdirSync(join(stagingDir, orphan), { mode: 0o700 });
    writeFileSync(join(stagingDir, orphan, "data"), "bytes", { mode: 0o600 });
    const s = await begun(DEV_A, inMemory(media(5000)));
    await sweeper().start();
    expect(readdirSync(stagingDir)).toEqual([s.session]);
  });

  test("start_sweep_orphan_row (an open row whose staging is gone fails INGEST_EXPIRED)", async () => {
    const s = await begun(DEV_A, inMemory(media(5000)));
    const kept = await begun(DEV_B, inMemory(media(6000)));
    await ingestDiscard(stagingDir, s.session);
    await sweeper().start();
    expect(store.get(s.session)).toMatchObject({ state: "failed", error: { code: "INGEST_EXPIRED" } });
    expect(state(kept.session)).toBe("open");
  });

  test("start_sweep_temp_in_sources (stale, not a placing row's tempName; a fresh one stays)", async () => {
    const s = await begun(DEV_A, inMemory(media(5000)));
    const p = await begun(DEV_B, inMemory(media(6000)), 1);
    expect(state(p.session)).toBe("placing");
    store.setTempName(p.session, TEMP(1));
    const sources = join(projectDir, "sources");
    mkdirSync(sources);
    for (const n of [0, 1, 2]) writeFileSync(join(sources, TEMP(n)), "x");
    for (const n of [0, 1]) utimesSync(join(sources, TEMP(n)), LONG_AGO, LONG_AGO);
    writeFileSync(join(sources, "clip-0123456789abcdef.mp4"), "placed");
    utimesSync(join(sources, "clip-0123456789abcdef.mp4"), LONG_AGO, LONG_AGO);
    await sweeper().start();
    // TEMP(0) is stale and nobody's; TEMP(1) is a placing row's; TEMP(2) is fresh.
    expect(readdirSync(sources).sort()).toEqual(["clip-0123456789abcdef.mp4", TEMP(1), TEMP(2)].sort());
    expect(state(s.session)).toBe("open");
  });

  test("the temporary a cut-off cross-volume copy left goes once its finish ran again", async () => {
    // The finish copied the staging into TEMP(3) and the server died before the place: the
    // staging is intact, so the restart finishes under a fresh name and TEMP(3) is nobody's.
    const c = inMemory(media(200_000));
    const s = await begun(DEV_A, c);
    for (let off = 0; off < c.size; off += MIB) await write(s.session, c, off, Math.min(MIB, c.size - off));
    expect(state(s.session)).toBe("placing");
    store.setTempName(s.session, TEMP(3));
    mkdirSync(join(projectDir, "sources"));
    writeFileSync(join(projectDir, "sources", TEMP(3)), c.slice(0, 1000));
    utimesSync(join(projectDir, "sources", TEMP(3)), LONG_AGO, LONG_AGO);
    const finisher = finisherOver();
    // Start: the placing rows first, then the sweep (`wiring.ts`'s order).
    await finisher.restart();
    await sweeper().start();
    expect(state(s.session)).toBe("done");
    expect(readdirSync(join(projectDir, "sources"))).toEqual([ingestPlacedName("clip.mp4", c.hash)]);
  });

  test("sweep_does_not_follow_planted_link (a staging folder swapped for a link to a victim: the victim survives)", async () => {
    const victim = join(tmp, "victim");
    mkdirSync(victim);
    writeFileSync(join(victim, "data"), "precious");
    const s = await begun(DEV_A, inMemory(media(5000)));
    await api.end(s.session, "cancelled");
    symlinkSync(victim, join(stagingDir, s.session));
    symlinkSync(victim, join(stagingDir, "01planted0000000000000000a"));
    await sweeper().start();
    expect(readdirSync(stagingDir)).toEqual([]);
    expect(readdirSync(victim)).toEqual(["data"]);
  });
});
