// Storage bindings (plan 4A Task 14): status, takeover, verify, rebuild, compact, txGet, the
// maintenance thread and its events. Real clocks: a local folder polls every 2 s and exports
// after 2 s, so a follower sees a commit within ~4–6 s.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { pathToFileURL } from "node:url";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { Engine, type FinNodeError, type PatchesPage } from "../index.js";

let tmp: string;
let serverData: string;
let projectDir: string;
let engines: Engine[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-node-storage-"));
  serverData = join(tmp, "server-data");
  projectDir = join(tmp, "My Project");
});

afterEach(async () => {
  const open = engines;
  engines = [];
  for (const e of open) {
    // Release any test hold first: a hung tick or long call blocks `close()` until released.
    try {
      e.releaseLongCallForTest();
    } catch {
      // already closed or panicked
    }
    try {
      e.releaseTickForTest();
    } catch {
      // already closed or panicked
    }
    await e.close().catch(() => undefined);
  }
  rmSync(tmp, { recursive: true, force: true });
});

function keep(e: Engine): Engine {
  engines.push(e);
  return e;
}

function tx(txId: string, baseRev: number, ops: unknown[]): string {
  return JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
}

const addAsset = {
  op: "asset.add",
  id: "$a",
  location: { root: { kind: "project" }, path: "media/a.mov" },
  duration: "600",
  video: { width: 1920, height: 1080, rate: "30" },
  audio: null,
  fingerprint: `fp2:${"f".repeat(64)}`,
};

async function rejection(p: Promise<unknown>): Promise<FinNodeError> {
  try {
    await p;
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a rejection");
}

type Event = { type: string; [k: string]: unknown };

/** Collects an engine's events. */
function listen(engine: Engine): Event[] {
  const events: Event[] = [];
  engine.onEvent((json) => events.push(JSON.parse(json) as Event));
  return events;
}

async function until<T>(f: () => T | undefined | Promise<T | undefined>, ms: number, what: string): Promise<T> {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v !== undefined) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/**
 * `p`, or a failure naming `what` once `ms` pass: a deadlock guard for a call made while a test
 * holds a tick, which must fail (so its `finally` releases the hold) well before Vitest's
 * timeout rather than wait on the hold. Not a latency budget.
 */
async function within<T>(p: Promise<T>, ms: number, what: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(`${what} did not answer within ${ms} ms while the hold lasted`)), ms);
  });
  try {
    return await Promise.race([p, late]);
  } finally {
    clearTimeout(timer);
  }
}

/** How long a call made during a held tick may take before it counts as waiting on the hold. */
const HELD_GUARD_MS = 8_000;

/** The engine's daily backups. */
function dailies(engine: Engine): string[] {
  try {
    return readdirSync(join(serverData, "projects", engine.projectId, "backups")).filter((n) => n.startsWith("daily-"));
  } catch {
    return [];
  }
}

/** Polls `status()` until a long call named `operation` has the store; returns that status. */
async function busyStatus(engine: Engine, operation: string) {
  return until(
    async () => {
      const st = JSON.parse(await engine.status());
      return st.busy?.operation === operation ? st : undefined;
    },
    3_000,
    `${operation} to run`,
  );
}

/** The segment files of `main` in the project folder. */
function segmentFiles(): string[] {
  try {
    return readdirSync(join(projectDir, ".finisher", "segments", "main"));
  } catch {
    return [];
  }
}

/**
 * Two exported segments and a manifest of them (`compact`'s phase 1) with no grace period:
 * the next tick finds its phase 2 due.
 */
async function compactionDue(engine: Engine): Promise<void> {
  engine.setCompactionGraceForTest(0);
  for (const [i, id] of ["tx-1", "tx-2"].entries()) {
    await engine.commit(tx(id, i, [addAsset]));
    // Exported means recorded as exported (`exportedThrough`), which compaction packs by: the
    // file appears before its read-back and that record (slow fsyncs on macOS widen the gap).
    await until(
      async () => {
        const main = JSON.parse(await engine.status()).branches.find((b: { name: string }) => b.name === "main");
        return segmentFiles().length === i + 1 && main?.exportedThrough === i + 1 ? true : undefined;
      },
      10_000,
      `${id} exported`,
    );
  }
  expect(JSON.parse(await engine.compact()).manifests).toHaveLength(1);
}

// Storage tests create real SQLite databases and wait on real-clock maintenance ticks (0.5–2 s),
// so keep a 30 s floor even under `FIN_STRICT_TIMING=1` without shrinking the 90 s non-strict guard.
const storageTimeout = Math.max(30_000, Number(process.env.FIN_TEST_TIMEOUT_MS) || 0);

describe("storage", { timeout: storageTimeout }, () => {
  test("status reports lease held and storage kind", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const status = JSON.parse(await engine.status());
    expect(status.projectId).toBe(engine.projectId);
    expect(status.storage).toBe("local");
    // Per branch (U2 stage 3 Task 12): `leases` by branch id, the server's `beat`.
    expect(status.leases.main.state).toBe("held");
    expect(status.lease).toBeUndefined();
    expect(status.leaseCheck).toBeUndefined();
    expect(typeof status.beat.ageServerMs).toBe("number");
    expect(status.beat.check).toBeNull();
    expect(status.readOnly).toBeNull();
    expect(status.branches).toEqual([expect.objectContaining({ branch: "main", head: 0 })]);
    expect(typeof status.incarnation).toBe("string");
    // Holding already: the status, unchanged (`main` without a branch, or named).
    expect(JSON.parse(await engine.takeover(false)).leases.main).toEqual(status.leases.main);
    expect(JSON.parse(await engine.takeover(false, "main")).leases.main).toEqual(status.leases.main);
  });

  test("takeover takes the named branch's lease; a branch that does not exist is BRANCH_NOT_FOUND", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const made = JSON.parse(await engine.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "side", from: "main" })));
    const side = made.branchInfo.id as string;
    // Its lease came with its create; a takeover by name or by id answers with it held.
    expect(JSON.parse(await engine.takeover(false, "side")).leases[side].state).toBe("held");
    expect(JSON.parse(await engine.takeover(false, side)).leases[side].state).toBe("held");
    const refused = await rejection(engine.takeover(false, "nope"));
    expect(refused.code).toBe("BRANCH_NOT_FOUND");
    expect(Object.keys(JSON.parse(await engine.status()).leases).sort()).toEqual([side, "main"].sort());
  });

  test("takeover of an archived branch takes its lease (a lease writes no records; the branch is still exported and compacted)", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const made = JSON.parse(await engine.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "old", from: "main" })));
    const old = made.branchInfo.id as string;
    await engine.branchSet(JSON.stringify({ txId: "b2", author: "test", branch: old, archived: true }));
    engine.releaseLeaseForTest(old);
    expect(JSON.parse(await engine.status()).leases[old]).toBeUndefined();
    // By id (a plain name never names an archived branch).
    expect(JSON.parse(await engine.takeover(false, old)).leases[old].state).toBe("held");
  });

  test("takeover of a name two active branches hold is BRANCH_AMBIGUOUS", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const b = keep(await Engine.open(join(tmp, "server-data-2"), projectDir));
    // B makes its `x` before it imports A's: two servers, one name (spec 4 §4.9.1).
    b.hangNextTickForTest("import");
    try {
      await until(() => (b.tickHungForTest() ? true : undefined), 10_000, "B's tick to stop in its import");
      await a.branchCreate(JSON.stringify({ txId: "ba", author: "test", name: "x", from: "main" }));
      await b.branchCreate(JSON.stringify({ txId: "bb", author: "test", name: "x", from: "main" }));
    } finally {
      b.releaseTickForTest();
    }
    const xs = async () => (JSON.parse(await b.branches(false)) as Array<{ name: string }>).filter((v) => v.name === "x").length;
    await until(async () => ((await xs()) === 2 ? true : undefined), 15_000, "B to import A's x");
    const refused = await rejection(b.takeover(false, "x"));
    expect(refused.code).toBe("BRANCH_AMBIGUOUS");
  }, 30_000);

  test("second engine on same folder follows and emits applied events", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const b = keep(await Engine.open(join(tmp, "server-data-2"), projectDir));
    const events = listen(b);
    const sb = JSON.parse(await b.status());
    expect(sb.leases.main.state).toBe("heldElsewhere");
    // `main`'s reason, not the project's.
    expect(sb.readOnly).toBeNull();
    expect(sb.branches[0].readOnly.reason).toBe("LEASE_HELD");
    expect((await rejection(b.commit(tx("tx-b", 0, [addAsset])))).code).toBe("PROJECT_READ_ONLY");
    const refused = await rejection(b.takeover(true));
    expect(refused.code).toBe("LEASE_TAKEOVER_REFUSED");

    await a.commit(tx("tx-1", 0, [addAsset]));
    const applied = await until(() => events.find((e) => e.type === "applied"), 10_000, "an applied event");
    expect((applied.tx as { tx: { txId: string }; rev: number }).tx.txId).toBe("tx-1");
    expect((applied.tx as { rev: number }).rev).toBe(1);
    expect(await b.head("main")).toBe(1);
    // The follower's first tick reports its status.
    expect(events.some((e) => e.type === "status")).toBe(true);
  }, 20_000);

  test("short calls answer while a follower's tick is in its folder I/O", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const b = keep(await Engine.open(join(tmp, "server-data-2"), projectDir));
    const events = listen(b);
    b.hangNextTickForTest("import");
    try {
      await until(() => (b.tickHungForTest() ? true : undefined), 10_000, "the tick to stop in its import");
      // The store mutex is free: reads answer while the tick stays held in its import I/O.
      const st = JSON.parse(await within(b.status(), HELD_GUARD_MS, "status"));
      expect(st.branches[0].readOnly.reason).toBe("LEASE_HELD");
      expect(await within(b.head("main"), HELD_GUARD_MS, "head")).toBe(0);
      expect(b.tickHungForTest()).toBe(true);
      await a.commit(tx("tx-1", 0, [addAsset]));
    } finally {
      b.releaseTickForTest();
    }
    await until(() => events.find((e) => e.type === "applied"), 15_000, "an applied event");
    expect(await b.head("main")).toBe(1);
  }, 25_000);

  test("a commit answers while the holder's tick writes a segment", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    a.hangNextTickForTest("export");
    try {
      await a.commit(tx("tx-1", 0, [addAsset]));
      await until(() => (a.tickHungForTest() ? true : undefined), 10_000, "the tick to stop before its write");
      // Probing and releasing the hold never take the store mutex, so a tick that kept the mutex
      // through its write fails here (and `finally` lets it go) instead of freezing Vitest.
      const c = JSON.parse(await within(a.commit(tx("tx-2", 1, [addAsset])), HELD_GUARD_MS, "the commit")) as {
        rev: number;
      };
      expect(c.rev).toBe(2);
      // The commit answered while the tick stayed held before writing the first segment.
      expect(a.tickHungForTest()).toBe(true);
    } finally {
      a.releaseTickForTest();
    }
    // Both reach a follower: the first segment now, the second after its own export delay.
    const b = keep(await Engine.open(join(tmp, "server-data-2"), projectDir));
    await until(async () => ((await b.head("main")) === 2 ? true : undefined), 15_000, "both records at b");
  }, 30_000);

  test("txGet returns committed tx or null", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const committed = await engine.commit(tx("tx-1", 0, [addAsset]));
    const got = await engine.txGet("tx-1");
    expect(got).not.toBeNull();
    expect(JSON.parse(got!)).toEqual(JSON.parse(committed));
    expect(await engine.txGet("tx-unknown")).toBeNull();
  });

  test("commit accepts an expected generation", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const { generation, ops } = JSON.parse(await engine.opsSinceAt("main", 0));
    expect(ops).toEqual([]);
    expect(generation).toEqual({ incarnation: expect.any(String), n: 0 });
    const c = JSON.parse(await engine.commit(tx("tx-1", 0, [addAsset]), JSON.stringify(generation)));
    expect(c.rev).toBe(1);
    const stale = { incarnation: "someotherincarnation", n: 0 };
    const err = await rejection(engine.commit(tx("tx-2", 1, [addAsset]), JSON.stringify(stale)));
    expect(err.code).toBe("HISTORY_REWOUND");
    expect((await rejection(engine.commit(tx("tx-3", 1, [addAsset]), "{bad"))).code).toBe("INVALID_OP");
    expect(await engine.acknowledgeRewind("main", 7)).toBe(false);
    expect(await engine.acknowledgeSalvage("project.fdb.corrupt-x")).toBe(false);
  });

  test("patchesPageAt answers records as patches, with the generation", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    // Minted ids carry the device tag (spec 4 §4.9.1): taken from the commits' bindings.
    const a1 = (JSON.parse(await engine.commit(tx("tx-1", 0, [addAsset]))) as { bindings: Record<string, string> }).bindings["$a"];
    const marker = { op: "marker.add", id: "$m", timeline: "tl1", at: "1", label: "intro" };
    const m1 = (JSON.parse(await engine.commit(tx("tx-2", 1, [marker]))) as { bindings: Record<string, string> }).bindings["$m"];
    const page = JSON.parse(await engine.patchesPageAt("main", 0)) as PatchesPage;
    expect(page.generation).toEqual(JSON.parse(await engine.opsSinceAt("main", 0)).generation);
    expect(page.patches.map((p) => p.rev)).toEqual([1, 2]);
    expect(page.patches[0]).toMatchObject({ rev: 1, txId: "tx-1", upserts: [{ kind: "asset", id: a1 }] });
    expect(page.patches[1]).toEqual({
      rev: 2,
      txId: "tx-2",
      author: "test",
      branch: "main",
      upserts: [
        {
          kind: "timeline",
          id: "tl1",
          value: {
            id: "tl1",
            name: "Timeline 1",
            rate: "30",
            resolution: { width: 1080, height: 1920 },
            markers: [{ id: m1, at: "1", label: "intro" }],
          },
          tracks: ["t1", "t2"],
        },
      ],
    });
    const revs = async (...a: [number, number?, number?]) =>
      (JSON.parse(await engine.patchesPageAt("main", ...a)) as PatchesPage).patches.map((p) => p.rev);
    expect(await revs(0, 1)).toEqual([1]);
    expect(await revs(0, undefined, 0)).toEqual([1]);
    expect(await revs(2)).toEqual([]);
    expect((await rejection(engine.patchesPageAt("main", -1))).code).toBe("INVALID_RANGE");
    expect((await rejection(engine.patchesPageAt("nope", 0))).code).toBe("BRANCH_NOT_FOUND");
  });

  test("verify returns report", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await engine.commit(tx("tx-1", 0, [addAsset]));
    const report = JSON.parse(await engine.verify());
    expect(report.ok).toBe(true);
    expect(report.checks.map((c: { name: string }) => c.name)).toContain("integrity_check");
  });

  test("rebuild and compact return reports", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await engine.commit(tx("tx-1", 0, [addAsset]));
    const rebuilt = JSON.parse(await engine.rebuild());
    expect(rebuilt.reason).toBe("manual");
    expect(rebuilt.rebuiltThrough).toBe(1);
    expect(await engine.head("main")).toBe(1);
    const events = listen(engine);
    const rebuiltEvent = await until(() => events.find((e) => e.type === "rebuilt"), 3_000, "a rebuilt event");
    expect(rebuiltEvent.incarnation).toBe(JSON.parse(await engine.status()).incarnation);
    const compacted = JSON.parse(await engine.compact());
    expect(compacted).toMatchObject({ packsWritten: 0, deletedTotal: 0 });
    expect(Array.isArray(compacted.manifests)).toBe(true);
  });

  test("a commit while verify runs fails with ENGINE_BUSY; status answers from its cache", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    expect(JSON.parse(await engine.status()).busy).toBeNull();
    engine.holdNextLongCallForTest();
    const verifying = engine.verify();
    try {
      await until(() => (engine.longCallHeldForTest() ? true : undefined), 3_000, "verify to hold");
      const during = await busyStatus(engine, "verify");
      expect(during.projectId).toBe(engine.projectId);
      expect(during.leases.main.state).toBe("held");
      expect(typeof during.busy.sinceMs).toBe("number");
      const busy = await rejection(engine.commit(tx("tx-1", 0, [addAsset])));
      expect(busy.code).toBe("ENGINE_BUSY");
      expect(busy.details.operation).toBe("verify");
      expect(typeof busy.fix).toBe("string");
      expect(engine.longCallHeldForTest()).toBe(true);
    } finally {
      engine.releaseLongCallForTest();
    }
    expect(JSON.parse(await verifying).ok).toBe(true);
    expect(JSON.parse(await engine.commit(tx("tx-1", 0, [addAsset]))).rev).toBe(1);
  });

  test("short calls during a long call answer ENGINE_BUSY at once, parking no pool thread (NODE-3)", () => {
    // A short call that parked for the store (the 250 ms wait NODE-3 removed) would hold one of
    // the pool's threads for 250 ms each: with the pool pinned to 2 threads (libuv reads
    // UV_THREADPOOL_SIZE once per process, so the check runs in a child), 128 calls take 16 s at
    // the least that way and fail the guard at half that; answered at once they take
    // milliseconds even under load.
    const script = `
      const { Engine } = await import(${JSON.stringify(pathToFileURL(join(import.meta.dirname, "..", "index.js")).href)});
      const engine = await Engine.create(process.env.SD, process.env.PD, "Demo", "30");
      engine.holdNextLongCallForTest();
      const verifying = engine.verify();
      const out = {};
      try {
        const end = Date.now() + 3_000;
        while (!engine.longCallHeldForTest() && Date.now() < end) await new Promise((r) => setTimeout(r, 20));
        const calls = Array.from({ length: 128 }, () => engine.head("main").then(() => "answered", (e) => e.code));
        let timer;
        const late = new Promise((r) => (timer = setTimeout(() => r("late"), 8_000)));
        out.codes = await Promise.race([Promise.all(calls), late]);
        clearTimeout(timer);
        out.held = engine.longCallHeldForTest();
      } finally {
        engine.releaseLongCallForTest();
      }
      out.verified = JSON.parse(await verifying).ok;
      await engine.close();
      console.log(JSON.stringify(out));
    `;
    const r = spawnSync(process.execPath, ["--input-type=module", "-e", script], {
      encoding: "utf8",
      env: { ...process.env, UV_THREADPOOL_SIZE: "2", SD: serverData, PD: projectDir },
      timeout: 60_000,
    });
    expect(r.status, r.stderr).toBe(0);
    const out = JSON.parse(r.stdout.trim().split("\n").at(-1) ?? "");
    expect(out.codes, "128 short calls did not answer within 8000 ms while verify was held").not.toBe("late");
    expect(new Set(out.codes)).toEqual(new Set(["ENGINE_BUSY"]));
    expect(out.held).toBe(true);
    expect(out.verified).toBe(true);
  }, 90_000);

  test("the daily backup due at open never makes a call ENGINE_BUSY", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    // The worst case: the backup starts at the first tick (not after 30 quiet seconds), and
    // stays inside its run for 1.5 s while the calls go on.
    engine.setAutoIdleForTest(0);
    engine.pauseAutoBackupForTest(1_500);
    let rev = 0;
    let during = 0;
    const call = async (i: number) => {
      const running = engine.autoBackupRunningForTest();
      if (i % 2 === 0) {
        rev = JSON.parse(await engine.commit(tx(`tx-${i}`, rev, [addAsset]))).rev;
      } else {
        expect(await engine.head("main")).toBe(rev);
      }
      if (running && engine.autoBackupRunningForTest()) during += 1;
    };
    // 50 short calls from the open on: the first right away, the rest once the backup runs.
    for (let i = 0; i < 10; i++) await call(i);
    await until(() => (engine.autoBackupRunningForTest() ? true : undefined), 5_000, "the backup to start");
    for (let i = 10; i < 50; i++) await call(i);
    expect(during).toBeGreaterThan(0);
    expect(JSON.parse(await engine.status()).busy).toBeNull();
    await until(() => (engine.autoBackupRunningForTest() ? undefined : true), 10_000, "the backup to finish");
    const dir = join(serverData, "projects", engine.projectId, "backups");
    const daily = readdirSync(dir).filter((n) => n.startsWith("daily-"));
    expect(daily).toHaveLength(1);
    expect(readdirSync(dir).filter((n) => n.endsWith(".tmp"))).toEqual([]);
    const db = new DatabaseSync(join(dir, daily[0]!), { readOnly: true });
    try {
      expect(db.prepare("PRAGMA integrity_check").get()).toEqual({ integrity_check: "ok" });
      // One snapshot: what was committed when the copy was taken.
      const { n } = db.prepare("SELECT COUNT(*) AS n FROM txs").get() as { n: number };
      expect(n).toBeLessThanOrEqual(25);
    } finally {
      db.close();
    }
  });

  test("a long call cancels a running automatic backup; it is taken later", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    engine.setAutoIdleForTest(0);
    engine.pauseAutoBackupForTest(60_000);
    await until(() => (engine.autoBackupRunningForTest() ? true : undefined), 5_000, "the backup to start");
    expect(JSON.parse(await engine.verify()).ok).toBe(true);
    expect(engine.autoBackupRunningForTest()).toBe(false);
    const dir = join(serverData, "projects", engine.projectId, "backups");
    expect(readdirSync(dir).filter((n) => n.startsWith("daily-") || n.endsWith(".tmp"))).toEqual([]);
    engine.pauseAutoBackupForTest(0);
    await until(
      () => (readdirSync(dir).some((n) => n.startsWith("daily-")) ? true : undefined),
      10_000,
      "the backup taken again",
    );
  });

  /** Records main's seed as differing from the log, as a background replay step would. */
  function seedDiffers(engine: Engine): void {
    const db = new DatabaseSync(join(serverData, "projects", engine.projectId, "project.fdb"));
    try {
      db.prepare(
        "INSERT INTO meta (key, value) VALUES ('seedDiffers.main', '1') ON CONFLICT(key) DO UPDATE SET value = excluded.value",
      ).run();
    } finally {
      db.close();
    }
  }

  /** An engine with one exported commit on main, whose seed is then found to differ. */
  async function differingSeed(): Promise<{ engine: Engine; incarnation: string }> {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await engine.commit(tx("tx-1", 0, [addAsset]));
    const status = async () => JSON.parse(await engine.status());
    await until(async () => ((await status()).branches[0].exportedThrough === 1 ? true : undefined), 10_000, "the export");
    const { incarnation } = await status();
    seedDiffers(engine);
    return { engine, incarnation };
  }

  async function swapped(engine: Engine, before: string): Promise<void> {
    await until(async () => (JSON.parse(await engine.status()).incarnation !== before ? true : undefined), 20_000, "the swap");
  }

  test("a differing seed is rebuilt in the background; its branch answers CATCHING_UP until the swap (#578)", async () => {
    const { engine, incarnation } = await differingSeed();
    const events = listen(engine);
    const refused = await rejection(engine.commit(tx("tx-2", 1, [addAsset])));
    expect(refused.code).toBe("PROJECT_READ_ONLY");
    expect(refused.details.reason).toBe("CATCHING_UP");
    engine.pauseAutoSeedRebuildForTest(1_000);
    engine.setAutoIdleForTest(0);
    await until(() => (engine.autoSeedRebuildRunningForTest() ? true : undefined), 10_000, "the rebuild to start");
    // While it builds, reads answer and writes are CATCHING_UP, never ENGINE_BUSY.
    expect(await engine.head("main")).toBe(1);
    expect((await rejection(engine.commit(tx("tx-2", 1, [addAsset])))).details.reason).toBe("CATCHING_UP");
    expect(JSON.parse(await engine.status()).busy).toBeNull();
    await swapped(engine, incarnation);
    await until(() => (events.some((e) => e.type === "rebuilt") ? true : undefined), 5_000, "the rebuilt event");
    const codes = (JSON.parse(await engine.status()).warnings as { code: string }[]).map((w) => w.code);
    expect(codes).not.toContain("SEED_DIFFERS");
    const rev = await until(
      async () => {
        try {
          return JSON.parse(await engine.commit(tx("tx-2", 1, [addAsset]))).rev as number;
        } catch {
          return undefined;
        }
      },
      5_000,
      "a writable branch",
    );
    expect(rev).toBe(2);
  });

  test("a long call cancels a running seed rebuild; it runs again later (#578)", async () => {
    const { engine, incarnation } = await differingSeed();
    engine.pauseAutoSeedRebuildForTest(60_000);
    engine.setAutoIdleForTest(0);
    await until(() => (engine.autoSeedRebuildRunningForTest() ? true : undefined), 10_000, "the rebuild to start");
    await engine.verify();
    // Cancelled, not waited out: the 60 s pause would end in a finished rebuild verify drops.
    expect(engine.autoSeedRebuildStopForTest()).toBe("cancelled");
    expect(engine.autoSeedRebuildRunningForTest()).toBe(false);
    const dir = join(serverData, "projects", engine.projectId);
    expect(readdirSync(dir).filter((n) => n.startsWith("project.fdb.rebuild-"))).toEqual([]);
    expect(JSON.parse(await engine.status()).incarnation).toBe(incarnation);
    engine.pauseAutoSeedRebuildForTest(0);
    await swapped(engine, incarnation);
  });

  test("a seed rebuild whose reconnect fails is fatal: maintenance stops, the project opens again (#762)", async () => {
    const { engine } = await differingSeed();
    const events = listen(engine);
    engine.failNextSeedRebuildReconnectForTest();
    engine.setAutoIdleForTest(0);
    const error = await until(() => events.find((e) => e.type === "error"), 20_000, "the error event");
    expect(error.error).toMatchObject({ code: "DB_ERROR", details: { reason: "DISCONNECTED" } });
    expect(error.fatal).toBe(true);
    await until(() => (engine.maintenanceRunningForTest() ? undefined : true), 5_000, "maintenance to stop");
    expect(events.filter((e) => e.type === "error")).toHaveLength(1);
    await engine.close().catch(() => undefined);
    const again = keep(await Engine.open(serverData, projectDir));
    expect(await again.head("main")).toBe(1);
  }, 40_000);

  test("a backup that finishes while a long call has the store, reaped meanwhile, is reported once (#762)", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    engine.setAutoIdleForTest(0);
    engine.pauseAutoBackupForTest(4_000);
    // The order: a tick finds the store open and reaps (held, the backup running), `verify`
    // takes the store, the backup finishes (it cannot tell the store), the reap keeps its
    // outcome, `verify`'s stop of the backup takes it.
    engine.holdNextBackupReapForTest();
    await until(() => (engine.backupReapHoldForTest() === "holding" ? true : undefined), 5_000, "the reap to hold");
    expect(JSON.parse(await engine.verify()).ok).toBe(true);
    expect(engine.backupReapHoldForTest()).toBe("inOrder");
    expect(dailies(engine)).toHaveLength(1);
    // Reported once, so not due again: one that was not runs again at a later poll (every 2 s),
    // finds today's backup present, and reports that.
    await sleep(5_000);
    expect(engine.autoBackupCountsForTest()).toEqual([1, 1]);
    expect(dailies(engine)).toHaveLength(1);
  }, 30_000);

  test("automatic work waits for a quiet engine", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    // Due at the first tick, but the engine has not been quiet for 30 s.
    for (let i = 0; i < 6; i++) {
      await sleep(250);
      expect(engine.autoBackupRunningForTest()).toBe(false);
    }
    expect(dailies(engine)).toEqual([]);
    // Quiet long enough (now 1 s): it starts.
    engine.setAutoIdleForTest(1_000);
    await until(() => (dailies(engine).length === 1 ? true : undefined), 10_000, "the backup");
  });

  test("restart with the same server data is writable at once", async () => {
    const first = await Engine.create(serverData, projectDir, "Demo", "30");
    await first.commit(tx("tx-1", 0, [addAsset]));
    await first.close();
    const again = keep(await Engine.open(serverData, projectDir));
    // Leases are taken on demand (U2 stage 3 Task 6): writable at once, held from the commit on.
    expect(JSON.parse(await again.status()).readOnly).toBeNull();
    expect(JSON.parse(await again.commit(tx("tx-2", 1, [addAsset]))).rev).toBe(2);
    expect(JSON.parse(await again.status()).leases.main.state).toBe("held");
  });

  test("events include status on lease change", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const events = listen(engine);
    const first = await until(() => events.find((e) => e.type === "status"), 3_000, "the first status event");
    const epoch = (first.status as { leases: { main: { epoch: number } } }).leases.main.epoch;
    // Losing `main`'s lease record fences this server (lost; re-acquired at a new epoch once its own claim is stale).
    rmSync(join(projectDir, ".finisher", "leases", "main.json"));
    const changed = await until(
      () =>
        events.find((e) => {
          const lease = (e.status as { leases?: { main?: { state: string; epoch?: number } } } | undefined)?.leases?.main;
          return e.type === "status" && lease !== undefined && (lease.state !== "held" || lease.epoch !== epoch);
        }),
      8_000,
      "a status event with another lease",
    );
    expect(changed.type).toBe("status");
  }, 15_000);

  test("close stops maintenance", async () => {
    const engine = await Engine.create(serverData, projectDir, "Demo", "30");
    const events = listen(engine);
    expect(engine.maintenanceRunningForTest()).toBe(true);
    await until(() => events.find((e) => e.type === "status"), 3_000, "a status event");
    await engine.close();
    expect(engine.maintenanceRunningForTest()).toBe(false);
    const seen = events.length;
    await sleep(1_200);
    expect(events.length).toBe(seen);
    expect((await rejection(engine.status())).code).toBe("ENGINE_CLOSED");
    // Closing twice is a no-op.
    await engine.close();
  });

  test("a panic in tick marks the engine panicked", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await engine.commit(tx("tx-1", 0, [addAsset]));
    const events = listen(engine);
    engine.panicNextTickForTest();
    const fatal = await until(() => events.find((e) => e.type === "error"), 3_000, "the error event");
    expect(fatal.fatal).toBe(true);
    expect((fatal.error as { code: string }).code).toBe("INTERNAL");
    const dead = await rejection(engine.head("main"));
    expect(dead.code).toBe("ENGINE_CLOSED");
    expect(dead.details.reason).toBe("panicked");
    expect(engine.maintenanceRunningForTest()).toBe(false);
    // The project reopens intact.
    const again = keep(await Engine.open(serverData, projectDir));
    expect(await again.head("main")).toBe(1);
  });

  test("a panic in a tick's folder I/O marks the engine panicked", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const b = keep(await Engine.open(join(tmp, "server-data-2"), projectDir));
    await a.commit(tx("tx-1", 0, [addAsset]));
    const events = listen(b);
    // Outside the store mutex: no step's own panic handling sees it.
    b.panicNextTickIoForTest("import");
    const fatal = await until(() => events.find((e) => e.type === "error"), 10_000, "the error event");
    expect(fatal.fatal).toBe(true);
    expect((fatal.error as { code: string }).code).toBe("INTERNAL");
    const dead = await rejection(b.head("main"));
    expect(dead.code).toBe("ENGINE_CLOSED");
    expect(dead.details.reason).toBe("panicked");
    expect(b.maintenanceRunningForTest()).toBe(false);
  }, 20_000);

  test("short calls answer while an automatic compaction step reads the folder", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await compactionDue(a);
    a.hangNextTickForTest("compactRead");
    try {
      a.setAutoIdleForTest(0);
      await until(() => (a.tickHungForTest() ? true : undefined), 10_000, "the step to stop in its read");
      // The store mutex is free: calls answer while the step stays held in its folder read.
      expect(JSON.parse(await within(a.status(), HELD_GUARD_MS, "status")).compaction.pending).toHaveLength(1);
      const c = JSON.parse(await within(a.commit(tx("tx-3", 2, [addAsset])), HELD_GUARD_MS, "the commit"));
      expect(c.rev).toBe(3);
      expect(a.tickHungForTest()).toBe(true);
    } finally {
      a.releaseTickForTest();
    }
    // Then it deletes the replaced segments (the commit meanwhile changes none of its checks).
    await until(
      async () => (JSON.parse(await a.status()).compaction.pending.length === 0 ? true : undefined),
      10_000,
      "the manifest finished",
    );
    expect(JSON.parse(await a.verify()).ok).toBe(true);
    const b = keep(await Engine.open(join(tmp, "server-data-2"), projectDir));
    await until(async () => ((await b.head("main")) === 3 ? true : undefined), 15_000, "every record at b");
  }, 40_000);

  test("a panic in an automatic compaction step's folder I/O marks the engine panicked", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await compactionDue(a);
    const events = listen(a);
    a.panicNextTickIoForTest("compactRead");
    a.setAutoIdleForTest(0);
    const fatal = await until(() => events.find((e) => e.type === "error"), 10_000, "the error event");
    expect(fatal.fatal).toBe(true);
    expect((fatal.error as { code: string }).code).toBe("INTERNAL");
    const dead = await rejection(a.head("main"));
    expect(dead.code).toBe("ENGINE_CLOSED");
    expect(dead.details.reason).toBe("panicked");
    expect(a.maintenanceRunningForTest()).toBe(false);
    // Nothing was deleted: the project reopens whole.
    const again = keep(await Engine.open(serverData, projectDir));
    expect(await again.head("main")).toBe(2);
    expect(JSON.parse(await again.verify()).ok).toBe(true);
  }, 30_000);

  test("a tick can be held at a compaction step's snapshot fence (#695)", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    // `compactSnapshotWrite` is the snapshot's fence (`TickPoint::CompactSnapshotWrite`), apart
    // from `compactWrite` (the packs'). Reaching it takes a branch past the 200-segment trigger
    // or a seed to supersede, which fin-store's tests drive (`compact_unlocked.rs`).
    a.hangNextTickForTest("compactSnapshotWrite");
    a.panicNextTickIoForTest("compactSnapshotWrite");
    a.releaseTickForTest();
    expect(a.tickHungForTest()).toBe(false);
    let thrown: FinNodeError | undefined;
    try {
      a.hangNextTickForTest("compactSnapshot" as never);
    } catch (e) {
      thrown = e as FinNodeError;
    }
    expect(thrown?.code).toBe("INVALID_OP");
  });

  test("records imported at open are announced as applied", async () => {
    const a = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await a.commit(tx("tx-1", 0, [addAsset]));
    const otherData = join(tmp, "server-data-2");
    // A first open builds B's database (announced as rebuilt).
    const fresh = await Engine.open(otherData, projectDir);
    const first = listen(fresh);
    await until(() => first.find((e) => e.type === "rebuilt"), 3_000, "the rebuilt event");
    await fresh.close();
    await a.commit(tx("tx-2", 1, [addAsset]));
    await a.close();
    const b = keep(await Engine.open(otherData, projectDir));
    expect(await b.head("main")).toBe(2);
    const events = listen(b);
    const ids = () => events.filter((e) => e.type === "applied").map((e) => (e.tx as { tx: { txId: string } }).tx.txId);
    // tx-1 may not have been exported when the first open built B's database.
    await until(() => (ids().includes("tx-2") ? true : undefined), 3_000, "tx-2 applied");
    expect(ids().slice(-1)).toEqual(["tx-2"]);
  });

  test("events before onEvent are buffered", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await until(async () => (engine.maintenanceRunningForTest() ? true : undefined), 1_000, "maintenance");
    await sleep(1_200);
    const events = listen(engine);
    expect(events.length).toBe(0);
    await until(() => events.find((e) => e.type === "status"), 1_000, "the buffered status event");
    expect(events.some((e) => e.type === "lagged")).toBe(false);
  });

  test("events are numbered as emitted; statusAt names the last one its status covers (review #39)", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const seen: Array<{ type: string; seq: number }> = [];
    engine.onEvent((json, seq) => seen.push({ type: (JSON.parse(json) as Event).type, seq }));
    // Emitted before the status is read: covered by it, though delivered later.
    engine.emitRewoundForTest("main", 1);
    engine.emitRewoundForTest("main", 2);
    const at = JSON.parse(await engine.statusAt()) as { status: { incarnation: string; busy: unknown }; seq: number };
    expect(at.status.incarnation).toBe(JSON.parse(await engine.status()).incarnation);
    expect(at.status.busy).toBeNull();
    engine.emitRewoundForTest("main", 3);
    await until(() => (seen.filter((e) => e.type === "rewound").length === 3 ? true : undefined), 1_000, "three rewinds");
    const seqs = seen.map((e) => e.seq);
    expect(seqs).toEqual([...seqs].sort((a, b) => a - b));
    expect(new Set(seqs).size).toBe(seqs.length);
    const rewinds = seen.filter((e) => e.type === "rewound").map((e) => e.seq);
    expect(rewinds[0]! <= at.seq && rewinds[1]! <= at.seq).toBe(true);
    expect(rewinds[2]).toBeGreaterThan(at.seq);
  });

  test("rewound events carry the generation and incarnation", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const events = listen(engine);
    engine.emitRewoundForTest("main", 3);
    const rewound = await until(() => events.find((e) => e.type === "rewound"), 1_000, "a rewound event");
    expect(rewound).toEqual({
      type: "rewound",
      branch: "main",
      fromRev: 3,
      quarantined: 1,
      own: false,
      generation: 1,
      incarnation: JSON.parse(await engine.status()).incarnation,
    });
  });

  test("a throwing onEvent callback becomes a process warning", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    const warnings: Error[] = [];
    const onWarning = (w: Error) => warnings.push(w);
    process.on("warning", onWarning);
    try {
      engine.onEvent(() => {
        throw new Error("callback bug");
      });
      engine.emitRewoundForTest("main", 1);
      const w = await until(() => warnings.find((x) => x.message.includes("callback bug")), 2_000, "the warning");
      expect((w as Error & { code?: string }).code).toBe("FIN_NODE_EVENT_CALLBACK");
    } finally {
      process.off("warning", onWarning);
    }
  });

  test("close inside the onEvent callback", async () => {
    const engine = await Engine.create(serverData, projectDir, "Demo", "30");
    let closing: Promise<void> | undefined;
    engine.onEvent(() => {
      closing ??= engine.close();
    });
    await until(() => (closing ? true : undefined), 3_000, "an event");
    await closing;
    expect(engine.maintenanceRunningForTest()).toBe(false);
    expect((await rejection(engine.head("main"))).code).toBe("ENGINE_CLOSED");
  });

  test("close during a long call waits for it; double close is a no-op", async () => {
    const engine = keep(await Engine.create(serverData, projectDir, "Demo", "30"));
    await engine.commit(tx("tx-1", 0, [addAsset]));
    engine.holdNextLongCallForTest();
    const verifying = engine.verify();
    let closing: Promise<void[]>;
    try {
      await until(() => (engine.longCallHeldForTest() ? true : undefined), 3_000, "verify to hold");
      await busyStatus(engine, "verify");
      closing = Promise.all([engine.close(), engine.close()]);
      expect(engine.longCallHeldForTest()).toBe(true);
    } finally {
      engine.releaseLongCallForTest();
    }
    await closing;
    expect(JSON.parse(await verifying).ok).toBe(true);
    expect((await rejection(engine.verify())).code).toBe("ENGINE_CLOSED");
    // Flushed on close: a reopen finds the record in the folder too.
    const again = keep(await Engine.open(join(tmp, "server-data-2"), projectDir));
    expect(await again.head("main")).toBe(1);
  });
});
