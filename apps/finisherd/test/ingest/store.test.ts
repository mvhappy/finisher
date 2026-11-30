// The remote-ingest session store: `control.db` chain `ingest` (plan 2026-11-28-remote-ingest
// Task 4).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../../src/control/db.ts";
import { CONTROL_CHAINS, ChainRegistry } from "../../src/control/migrations.ts";
import { IngestStore, type NewIngestSession, type PlacedFile } from "../../src/ingest/store.ts";

let dir: string;
const open: ControlStore[] = [];
let now = 1_000_000;
const clock = (): number => now;
const HOUR = 3_600_000;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "ingest-store-"));
  now = 1_000_000;
});

afterEach(async () => {
  await Promise.all(open.splice(0).map((s) => s.close()));
  rmSync(dir, { recursive: true, force: true });
});

function control(chains?: ChainRegistry): ControlStore {
  const s = openControlStore(dir, { serverId: "sid-1", checkpoint: false, clock, ...(chains ? { chains } : {}) });
  open.push(s);
  return s;
}

const meta = (s: ControlStore, key: string): string | undefined =>
  (s.db.prepare("SELECT value FROM meta WHERE key = ?").get(key) as { value: string } | undefined)?.value;

const hash = (c: string): string => `blake3:${c.repeat(64)}`;

let seq = 0;
function session(over: Partial<NewIngestSession> = {}): NewIngestSession {
  seq += 1;
  return {
    id: `01jdq${String(seq).padStart(21, "0")}`,
    device: "dev-a",
    projectId: "p1",
    name: "clip.mp4",
    bytes: 1000,
    contentHash: hash("a"),
    chunkBytes: 100,
    rootIdentity: "root-1",
    ...over,
  };
}

function placed(over: Partial<PlacedFile> = {}): PlacedFile {
  return {
    projectId: "p1",
    path: "sources/clip-aaaaaaaaaaaaaaaa.mp4",
    contentHash: hash("a"),
    fingerprint: `fp2:${"b".repeat(64)}`,
    bytes: 1000,
    mtimeNs: "1700000000000000000",
    dev: "42",
    ino: "7",
    displayName: "clip.mp4",
    ...over,
  };
}

describe("ingest session store", () => {
  test("chain_registers_and_migrates", async () => {
    expect(CONTROL_CHAINS.get("ingest")?.formatVersion).toBe(1);
    // An existing database with `core` only gains the `ingest` chain at the next open.
    const coreOnly = new ChainRegistry();
    const core = CONTROL_CHAINS.get("core")!;
    coreOnly.register("core", core.migrations, core);
    const old = control(coreOnly);
    expect(meta(old, "formatVersion.ingest")).toBeUndefined();
    await old.close();
    open.splice(0);
    const s = control();
    expect(meta(s, "formatVersion.ingest")).toBe("1");
    expect(meta(s, "minReaderVersion.ingest")).toBe("1");
    const tables = (s.db.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").all() as Array<{ name: string }>).map((t) => t.name);
    expect(tables).toEqual(expect.arrayContaining(["ingest_sessions", "ingest_placed"]));
    const indexes = (s.db.prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name = 'ingest_sessions'").all() as Array<{ name: string }>).map((t) => t.name);
    expect(indexes).toEqual(expect.arrayContaining(["ingest_sessions_open", "ingest_sessions_device", "ingest_sessions_project", "ingest_sessions_touched"]));
  });

  test("a new session starts open at offset 0, created and touched now", () => {
    const store = new IngestStore(control().db, clock);
    const s = session({ kind: "media" });
    store.insert(s);
    expect(store.get(s.id)).toEqual({ ...s, offset: 0, tempName: null, state: "open", result: null, error: null, createdAt: now, touchedAt: now });
    expect(store.get("nope")).toBeUndefined();
  });

  test("open_unique_per_device_project_hash", () => {
    const store = new IngestStore(control().db, clock);
    const first = session();
    store.insert(first);
    expect(store.openFor("dev-a", "p1", hash("a"))?.id).toBe(first.id);
    // A second open session of the same device, project and hash is refused by the partial index.
    expect(() => store.insert(session())).toThrow(/UNIQUE/);
    // Another device, project or hash is a session of its own.
    store.insert(session({ device: "dev-b" }));
    store.insert(session({ projectId: "p2" }));
    store.insert(session({ contentHash: hash("c") }));
    // A placing session still holds the slot.
    store.advance(first.id, 0, 1000);
    expect(store.toPlacing(first.id)).toBe(true);
    expect(() => store.insert(session())).toThrow(/UNIQUE/);
    expect(store.openFor("dev-a", "p1", hash("a"))?.state).toBe("placing");
    // Once it has ended, the same triple may open again.
    expect(store.end(first.id, "failed", { error: { code: "INGEST_HASH_MISMATCH" } })).toBe(true);
    expect(store.openFor("dev-a", "p1", hash("a"))).toBeUndefined();
    const again = session();
    store.insert(again);
    expect(store.openFor("dev-a", "p1", hash("a"))?.id).toBe(again.id);
  });

  test("offset_only_grows", () => {
    const store = new IngestStore(control().db, clock);
    const s = session();
    store.insert(s);
    now += 5;
    expect(store.advance(s.id, 0, 100)).toBe(true);
    expect(store.get(s.id)).toMatchObject({ offset: 100, touchedAt: now });
    // A stale `from` (a second writer, a replayed chunk) does not move it.
    expect(store.advance(s.id, 0, 200)).toBe(false);
    // Not backwards, not standing still, not past the declared size.
    expect(store.advance(s.id, 100, 50)).toBe(false);
    expect(store.advance(s.id, 100, 100)).toBe(false);
    expect(store.advance(s.id, 100, 1001)).toBe(false);
    expect(store.get(s.id)?.offset).toBe(100);
    expect(store.advance(s.id, 100, 1000)).toBe(true);
    // Placing needs every byte; then no chunk moves it again.
    expect(store.toPlacing(s.id)).toBe(true);
    expect(store.advance(s.id, 1000, 1000)).toBe(false);
    // An ended session never advances (revocation racing a chunk writer: plan Task 8).
    const t = session({ contentHash: hash("c") });
    store.insert(t);
    expect(store.toPlacing(t.id)).toBe(false);
    expect(store.end(t.id, "cancelled")).toBe(true);
    expect(store.advance(t.id, 0, 100)).toBe(false);
    expect(store.get(t.id)).toMatchObject({ offset: 0, state: "cancelled" });
  });

  test("ending a session: only from open or placing, once, with its result or error", () => {
    const store = new IngestStore(control().db, clock);
    const s = session();
    store.insert(s);
    store.advance(s.id, 0, 1000);
    store.toPlacing(s.id);
    store.setTempName(s.id, ".~fin-01jdq000000000000000000000.tmp");
    const result = {
      location: { root: { kind: "project" as const }, path: "sources/clip-aaaaaaaaaaaaaaaa.mp4" },
      path: "/srv/p1/sources/clip-aaaaaaaaaaaaaaaa.mp4",
      fingerprint: `fp2:${"b".repeat(64)}`,
      contentHash: hash("a"),
      bytes: 1000,
      displayName: "clip.mp4",
    };
    now += 9;
    expect(store.end(s.id, "done", { result })).toBe(true);
    expect(store.get(s.id)).toMatchObject({ state: "done", result, error: null, tempName: ".~fin-01jdq000000000000000000000.tmp", touchedAt: now });
    // An ended session stays as it ended.
    expect(store.end(s.id, "failed", { error: { code: "INTERNAL" } })).toBe(false);
    expect(store.end(s.id, "expired")).toBe(false);
    expect(store.get(s.id)?.state).toBe("done");
    // `done` is reached only from `placing`.
    const t = session({ contentHash: hash("c") });
    store.insert(t);
    expect(store.end(t.id, "done", { result })).toBe(false);
    expect(store.end(t.id, "failed", { error: { code: "ASSET_TYPE_UNSUPPORTED", details: { kind: "elf" } } })).toBe(true);
    expect(store.get(t.id)).toMatchObject({ state: "failed", error: { code: "ASSET_TYPE_UNSUPPORTED", details: { kind: "elf" } } });
  });

  test("sums_reserved_by_device_and_server", () => {
    const store = new IngestStore(control().db, clock);
    expect(store.reserved("dev-a")).toEqual({ device: { sessions: 0, bytes: 0 }, server: { sessions: 0, bytes: 0 } });
    const a1 = session({ bytes: 1000 });
    const a2 = session({ bytes: 300, contentHash: hash("c") });
    const b1 = session({ device: "dev-b", bytes: 50 });
    const ended = session({ bytes: 7000, contentHash: hash("d") });
    for (const s of [a1, a2, b1, ended]) store.insert(s);
    store.end(ended.id, "cancelled");
    // Half-written still reserves its declared size: `bytes − 0`, not `bytes − offset`.
    store.advance(a1.id, 0, 600);
    // A placing session holds its reservation until it ends.
    store.advance(a2.id, 0, 300);
    store.toPlacing(a2.id);
    expect(store.reserved("dev-a")).toEqual({ device: { sessions: 2, bytes: 1300 }, server: { sessions: 3, bytes: 1350 } });
    expect(store.reserved("dev-b")).toEqual({ device: { sessions: 1, bytes: 50 }, server: { sessions: 3, bytes: 1350 } });
    expect(store.reserved("dev-z")).toEqual({ device: { sessions: 0, bytes: 0 }, server: { sessions: 3, bytes: 1350 } });
  });

  test("sums_unwritten", () => {
    const store = new IngestStore(control().db, clock);
    expect(store.unwritten()).toBe(0);
    const a = session({ bytes: 1000 });
    const b = session({ device: "dev-b", bytes: 500 });
    const c = session({ bytes: 400, contentHash: hash("c") });
    const gone = session({ bytes: 9000, contentHash: hash("d") });
    for (const s of [a, b, c, gone]) store.insert(s);
    store.advance(a.id, 0, 600);
    store.advance(c.id, 0, 400);
    store.toPlacing(c.id);
    store.end(gone.id, "expired");
    // Σ (bytes − offset) of open and placing sessions: 400 + 500 + 0.
    expect(store.unwritten()).toBe(900);
  });

  test("expired_query (idle and absolute)", () => {
    const store = new IngestStore(control().db, clock);
    const idleMs = 48 * HOUR;
    const maxAgeMs = 30 * 24 * HOUR;
    const t0 = now;
    const idle = session();
    const active = session({ contentHash: hash("c") });
    const fresh = session({ contentHash: hash("d") });
    store.insert(idle);
    store.insert(active);
    // Chunks keep `active` touched; `idle` sits since t0.
    now = t0 + idleMs - 1;
    store.insert(fresh);
    store.advance(active.id, 0, 100);
    expect(store.expired(now, idleMs, maxAgeMs)).toEqual([]);
    now = t0 + idleMs;
    expect(store.expired(now, idleMs, maxAgeMs).map((r) => r.id)).toEqual([idle.id]);
    // Absolute age: still active (touched an hour ago), but 30 days old.
    for (let at = t0 + 2 * HOUR; at < t0 + maxAgeMs; at += 24 * HOUR) {
      now = at;
      store.advance(active.id, store.get(active.id)!.offset, store.get(active.id)!.offset + 1);
      store.advance(fresh.id, store.get(fresh.id)!.offset, store.get(fresh.id)!.offset + 1);
    }
    now = t0 + maxAgeMs;
    expect(now - store.get(active.id)!.touchedAt).toBeLessThan(idleMs);
    expect(store.expired(now, idleMs, maxAgeMs).map((r) => r.id).sort()).toEqual([idle.id, active.id].sort());
    // Ended sessions are not "expired" again.
    store.end(idle.id, "expired");
    expect(store.expired(now, idleMs, maxAgeMs).map((r) => r.id)).toEqual([active.id]);
    // A placing session expires too (its project left closed: Owner question 8).
    store.end(active.id, "expired");
    store.advance(fresh.id, store.get(fresh.id)!.offset, 1000);
    store.toPlacing(fresh.id);
    now += idleMs;
    expect(store.expired(now, idleMs, maxAgeMs).map((r) => r.id)).toEqual([fresh.id]);
  });

  test("list_only_own", () => {
    const store = new IngestStore(control().db, clock);
    const a1 = session();
    now += 1;
    const a2 = session({ projectId: "p2" });
    const b1 = session({ device: "dev-b" });
    for (const s of [a1, a2, b1]) store.insert(s);
    store.end(a1.id, "cancelled");
    expect(store.list("dev-a").map((r) => r.id)).toEqual([a1.id, a2.id]);
    expect(store.list("dev-a", "p2").map((r) => r.id)).toEqual([a2.id]);
    expect(store.list("dev-b").map((r) => r.id)).toEqual([b1.id]);
    expect(store.list("dev-z")).toEqual([]);
    // One session by id, only for its own device.
    expect(store.own(a2.id, "dev-a")?.id).toBe(a2.id);
    expect(store.own(a2.id, "dev-b")).toBeUndefined();
  });

  test("ended rows are pruned after the keep window; open and placing ones never", () => {
    const store = new IngestStore(control().db, clock);
    const done = session();
    const live = session({ contentHash: hash("c") });
    store.insert(done);
    store.insert(live);
    store.end(done.id, "cancelled");
    now += 7 * 24 * HOUR;
    expect(store.prune(now - 7 * 24 * HOUR + 1)).toBe(1);
    expect(store.get(done.id)).toBeUndefined();
    expect(store.get(live.id)?.state).toBe("open");
  });

  test("placed_keeps_display_name", () => {
    const store = new IngestStore(control().db, clock);
    const p = placed({ displayName: "відео 🎬.mp4" });
    store.putPlaced(p);
    expect(store.placed("p1", p.path)).toEqual(p);
    expect(store.placedByHash("p1", hash("a"))).toEqual([p]);
    expect(store.placedByHash("p2", hash("a"))).toEqual([]);
    expect(store.placedByHash("p1", hash("c"))).toEqual([]);
    // Placing the same path again (the same bytes reused, `created: false`) keeps one row, updated.
    const again = { ...p, mtimeNs: "1700000000000000001", displayName: "clip again.mp4" };
    store.putPlaced(again);
    expect(store.placedByHash("p1", hash("a"))).toEqual([again]);
    // Dropping it (the file is gone or changed: Task 5's `fp2` re-check).
    store.dropPlaced("p1", p.path);
    expect(store.placed("p1", p.path)).toBeUndefined();
  });
});
